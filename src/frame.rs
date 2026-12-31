//! Affine placements: how a group's own coordinates map into its surroundings.

use glam::{DAffine3, DMat3, DVec3};

/// Whether the transform turns outward windings inward.
pub fn mirrored(xf: &DAffine3) -> bool {
    xf.matrix3.determinant() < 0.0
}
/// Takes normals along; unlike the plain matrix it stays right under uneven scaling,
/// and it keeps outward normals outward when mirroring. Results are not normalised.
pub fn normal_matrix(xf: &DAffine3) -> DMat3 {
    xf.matrix3.inverse().transpose()
}
/// Finite, and far enough from flat to be inverted without losing the geometry.
pub fn usable(xf: &DAffine3) -> bool {
    let m = &xf.matrix3;
    let size = [m.x_axis, m.y_axis, m.z_axis].map(DVec3::length);
    xf.is_finite()
        && size.iter().all(|s| (1e-6..=1e6).contains(s))
        && m.determinant().abs() > 1e-6 * size.iter().product::<f64>()
}

/// The coordinate system of the group being edited, seen from the world.
///
/// Tools work on points and directions in the group's own coordinates. Lengths
/// shown to or typed by the user are world lengths; this converts between the two.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    xf: DAffine3,
    inv: DAffine3,
    normals: DMat3,
}

impl Frame {
    pub fn new(xf: DAffine3) -> Self {
        Self { xf, inv: xf.inverse(), normals: normal_matrix(&xf) }
    }
    /// Local point → world.
    pub fn world(&self, p: DVec3) -> DVec3 {
        self.xf.transform_point3(p)
    }
    /// World point → local.
    pub fn local(&self, p: DVec3) -> DVec3 {
        self.inv.transform_point3(p)
    }
    /// Local displacement → world.
    pub fn vector(&self, v: DVec3) -> DVec3 {
        self.xf.transform_vector3(v)
    }
    /// World length of a local displacement.
    pub fn len(&self, v: DVec3) -> f64 {
        self.vector(v).length()
    }
    /// World distance between local points.
    pub fn dist(&self, a: DVec3, b: DVec3) -> f64 {
        self.len(b - a)
    }
    /// Local displacement in direction `dir` whose world length is `len`.
    pub fn along(&self, dir: DVec3, len: f64) -> Option<DVec3> {
        let k = self.len(dir);
        (k > 1e-12).then(|| dir * (len / k))
    }
    /// Local surface normal → world, unit length.
    pub fn normal(&self, n: DVec3) -> DVec3 {
        (self.normals * n).normalize_or(DVec3::Z)
    }
    /// World surface normal → local, unit length.
    pub fn local_normal(&self, n: DVec3) -> DVec3 {
        (self.xf.matrix3.transpose() * n).normalize_or(DVec3::Z)
    }
    /// World area of a local surface with unit normal `n`.
    pub fn area(&self, n: DVec3, area: f64) -> f64 {
        area * self.volume(1.0) * (self.normals * n).length()
    }
    pub fn volume(&self, volume: f64) -> f64 {
        volume * self.xf.matrix3.determinant().abs()
    }
    /// The group's axes at its origin with their scale removed, for grid and axis lines.
    pub fn guides(&self) -> DAffine3 {
        let m = &self.xf.matrix3;
        let m = DMat3::from_cols(m.x_axis.normalize(), m.y_axis.normalize(), m.z_axis.normalize());
        DAffine3 { matrix3: m, translation: self.xf.translation }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DQuat, dvec3};

    #[test]
    fn lengths_normals_and_areas_under_uneven_mirrored_scale() {
        let xf = DAffine3::from_scale_rotation_translation(
            dvec3(-2.0, 1.0, 0.5),
            DQuat::from_axis_angle(dvec3(1., 2., 3.).normalize(), 0.7),
            dvec3(4., 5., 6.),
        );
        assert!(mirrored(&xf) && usable(&xf));
        let f = Frame::new(xf);
        // Triangle in a slanted plane.
        let (a, b, c) = (dvec3(1., 0., 0.), dvec3(0., 1., 0.), dvec3(0., 0., 1.));
        let n = dvec3(1., 1., 1.).normalize();
        let area = (b - a).cross(c - a).length() * 0.5;
        let [wa, wb, wc] = [a, b, c].map(|p| f.world(p));
        let cross = (wb - wa).cross(wc - wa);
        assert!((f.area(n, area) - cross.length() * 0.5).abs() < 1e-12);
        // Mirroring reverses the winding but not the outward side.
        assert!((f.normal(n) + cross.normalize()).length() < 1e-12);
        assert!((f.local_normal(f.normal(n)) - n).length() < 1e-12);
        assert!(f.local(wa).distance(a) < 1e-12);
        let v = f.along(b - a, 3.0).unwrap();
        assert!((f.len(v) - 3.0).abs() < 1e-12 && v.cross(b - a).length() < 1e-12);
        assert!(f.along(DVec3::ZERO, 1.0).is_none());
    }

    #[test]
    fn flat_transforms_are_refused() {
        assert!(!usable(&DAffine3::from_scale(dvec3(1., 0., 1.))));
        assert!(!usable(&DAffine3::from_translation(dvec3(f64::NAN, 0., 0.))));
        let shear = DAffine3::from_mat3(DMat3::from_cols(DVec3::X, dvec3(1., 1e-9, 0.), DVec3::Z));
        assert!(!usable(&shear));
        assert!(usable(&DAffine3::from_scale(DVec3::splat(1e-3))));
    }
}
