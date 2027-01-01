//! Materials of a .skp file and how their pictures lie on faces.

use super::{Loss, Report};
use crate::geom::newell;
use crate::look::Rgb;
use crate::material::{Material, Materials, Paint, Picture, Texture, Uv};
use glam::{DVec2, DVec3};
use openskp::model::{Face, SkpModel};
use std::collections::HashMap;
use std::sync::Arc;

pub const INCH: f64 = 0.0254;
/// More than that many materials become plain colours.
const MOST: usize = 2000;
/// Pictures whose colours are changed are made smaller than this first.
const TINTED_SIDE: u32 = 1024;

/// The materials in use, made when something first asks for them.
pub struct Paints<'a> {
    m: &'a SkpModel,
    known: HashMap<i64, Option<Paint>>,
    pub all: Materials,
}

impl<'a> Paints<'a> {
    pub fn new(m: &'a SkpModel) -> Self {
        Self { m, known: HashMap::new(), all: Materials::default() }
    }
    /// The paint of a whole group, or of a face without a picture on it.
    pub fn of(&mut self, id: Option<i64>, report: &mut Report) -> Option<Paint> {
        let id = id?;
        if let Some(p) = self.known.get(&id) {
            return *p;
        }
        let paint = self.m.material_by_id(id).map(|m| self.make(m, report));
        self.known.insert(id, paint);
        paint
    }
    fn make(&mut self, m: &openskp::model::Material, report: &mut Report) -> Paint {
        let [r, g, b, _] = m.color;
        let color = [r, g, b];
        if self.known.len() >= MOST {
            report.add(Loss::Materials, 1);
            return color.into();
        }
        // "[Name]" is one that came with SketchUp, "*1" one that was given no name.
        let stem = super::clean(m.name.trim_matches(['[', ']']));
        let stem = if stem.is_empty() || stem.starts_with('*') { format!("Malzeme {}", stem.trim_start_matches('*')) } else { stem };
        let mut new = Material::new(self.all.free_name(stem.trim()), color);
        if m.transparency.is_finite() {
            new.alpha = (m.transparency.clamp(0.0, 1.0) * 255.0).round().max(1.0) as u8;
        }
        if let Some(t) = &m.texture {
            match texture(t, m.colorized.then_some((color, m.colorize_type == 1))) {
                Some(t) => new.texture = Some(t),
                None => report.add(Loss::Textures, 1),
            }
        }
        let id = new.id;
        self.all.add(Arc::new(new));
        Paint::of(id)
    }

    /// What a face is painted with. `n` is its front.
    ///
    /// The one place that decides between front and back: faces here have a single paint so
    /// far, which is that of the front, or that of the back when the front has none.
    pub fn face(&mut self, f: &Face, n: DVec3, loops: &[Vec<u32>], verts: &[DVec3], moved: DVec3, report: &mut Report) -> Option<Paint> {
        let differs = f.back_material_id.is_some() && f.material_id.is_some() && f.back_material_id != f.material_id;
        report.add(Loss::Backs, differs as usize);
        let front = f.material_id.is_some();
        let (id, t, projected) =
            if front { (f.material_id, f.uv_transform, f.uv_projected) } else { (f.back_material_id, f.uv_transform_back, f.uv_projected_back) };
        let paint = self.of(id, report)?;
        if self.all.get(paint.id()?)?.texture.is_none() {
            return Some(paint);
        }
        let corners: Vec<DVec3> = loops.first()?.iter().map(|v| verts[*v as usize] - moved).collect();
        let (uv, exact) = lie(t.as_ref(), n, &corners);
        report.add(Loss::Warped, !(exact && !projected) as usize);
        let uv = uv.and_then(|uv| uv.moved(&glam::DAffine3::from_translation(moved)));
        Some(uv.map_or(paint, |uv| paint.placed(uv)))
    }
}

/// Axes in which the picture on a face is laid out.
fn axes(n: DVec3) -> (DVec3, DVec3) {
    let x = DVec3::new(-n.y, n.x, 0.0);
    if x.length() < 1e-6 { (DVec3::X * n.z.signum(), DVec3::Y) } else { (x.normalize(), n.cross(x.normalize())) }
}

/// How a picture lies on a face, None for the usual way, and whether that is exact.
fn lie(t: Option<&[f64; 9]>, n: DVec3, corners: &[DVec3]) -> (Option<Uv>, bool) {
    let (x, y) = axes(n);
    let plain = Uv { u: [x.x, x.y, x.z, 0.0], v: [y.x, y.y, y.z, 0.0], projected: false };
    // Seen from below the usual way here is the other way round.
    let usual = if n.z < -1.0 + 1e-9 { Some(plain) } else { None };
    let Some(m) = t.filter(|t| **t != [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]) else { return (usual, true) };
    // The file tells where on the face a place in the picture is, in inches.
    let m = glam::DMat3::from_cols_slice(m);
    let inverse = m.inverse();
    if !(m.determinant().abs() > 1e-12 && inverse.is_finite()) {
        return (usual, false);
    }
    let at = |p: DVec3| {
        let q = inverse * DVec3::new(p.dot(x) / INCH, p.dot(y) / INCH, 1.0);
        DVec2::new(q.x / q.z, q.y / q.z) * INCH
    };
    let straight = inverse.x_axis.z.abs() < 1e-12 && inverse.y_axis.z.abs() < 1e-12;
    let uv = if straight {
        let (w, o) = (inverse.z_axis.z, at(DVec3::ZERO));
        let (u, v) = ((x * inverse.x_axis.x + y * inverse.y_axis.x) / w, (x * inverse.x_axis.y + y * inverse.y_axis.y) / w);
        Uv { u: [u.x, u.y, u.z, o.x], v: [v.x, v.y, v.z, o.y], projected: false }
    } else {
        // Stretched in perspective, which has no counterpart: right at three corners.
        let [a, b, c] = wide(corners);
        match Uv::through([a, b, c], [at(a), at(b), at(c)]) {
            Some(uv) => uv,
            None => return (usual, false),
        }
    };
    let sound = uv.u.iter().chain(&uv.v).all(|x| x.abs() < 1e9);
    if sound { (Some(uv), straight) } else { (usual, false) }
}
/// Three corners that are well apart and not in a line.
fn wide(p: &[DVec3]) -> [DVec3; 3] {
    let Some(&a) = p.first() else { return [DVec3::ZERO; 3] };
    let far = |f: &dyn Fn(DVec3) -> f64| p.iter().copied().max_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap_or(a);
    let b = far(&|q| q.distance_squared(a));
    let c = far(&|q| newell(&[a, b, q]).length_squared());
    [a, b, c]
}

fn texture(t: &openskp::model::Texture, tint: Option<(Rgb, bool)>) -> Option<Texture> {
    let size = [t.width * INCH, t.height * INCH];
    if !size.iter().all(|s| (1e-4..=1e5).contains(s)) {
        return None;
    }
    let bytes = t.data.as_ref()?;
    let name = crate::material::picture::bare_name(&t.filename);
    let mut image = Picture::new(&name, bytes.to_vec()).ok()?;
    if let Some((to, whole)) = tint {
        let scale = (TINTED_SIDE as f64 / image.size[0].max(image.size[1]) as f64).min(1.0);
        let [w, h] = image.size.map(|s| ((s as f64 * scale).round() as u32).max(1));
        let mut pixels = image.pixels(w, h)?;
        recolour(&mut pixels, to, whole);
        image = Picture::from_pixels(&name, w, h, pixels)?;
    }
    Some(Texture { size, image: Arc::new(image) })
}

/// Hue as a fraction of the circle, lightness and saturation.
fn hls(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c;
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 1e-6 {
        return [0.0, l, 0.0];
    }
    let s = if l <= 0.5 { d / (hi + lo) } else { d / (2.0 - hi - lo) };
    let h = if r == hi {
        (g - b) / d
    } else if g == hi {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    };
    [(h / 6.0).rem_euclid(1.0), l, s]
}
fn rgb([h, l, s]: [f32; 3]) -> [f32; 3] {
    let hi = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let lo = 2.0 * l - hi;
    [1.0 / 3.0, 0.0, -1.0 / 3.0].map(|off| {
        let t = (h + off).rem_euclid(1.0) * 6.0;
        lo + (hi - lo) * (2.0 - (t - 2.0).abs()).clamp(0.0, 1.0)
    })
}
/// Gives a picture another colour on average, the way SketchUp does: each pixel is shifted
/// by the difference, or takes the hue altogether.
fn recolour(rgba: &mut [u8], to: Rgb, whole: bool) {
    let n = (rgba.len() / 4).max(1) as f64;
    let mean = [0, 1, 2].map(|i| (rgba.iter().skip(i).step_by(4).map(|c| *c as f64).sum::<f64>() / n / 255.0) as f32);
    let (from, to) = (hls(mean), hls(to.map(|c| c as f32 / 255.0)));
    let by = [to[0] - from[0], to[1] - from[1], if to[2] == 0.0 { -1.0 } else { to[2] - from[2] }];
    for p in rgba.chunks_exact_mut(4) {
        let [h, l, s] = hls([p[0], p[1], p[2]].map(|c| c as f32 / 255.0));
        let hue = if whole || s == 0.0 { to[0] } else { h + by[0] };
        let new = rgb([hue, (l + by[1]).clamp(0.01, 1.0), (s + by[2]).clamp(0.0, 1.0)]);
        (0..3).for_each(|i| p[i] = (new[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The square metre that SketchUp's own numbers below are about.
    fn square() -> [DVec3; 4] {
        [(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| DVec3::new(x, y, 0.0))
    }

    #[test]
    fn pictures_lie_as_the_file_says() {
        // Turned by a quarter and shifted by an inch, on a face seen from below.
        let t = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 1.0];
        let (uv, exact) = lie(Some(&t), DVec3::NEG_Z, &square());
        let uv = uv.unwrap();
        assert!(exact);
        // A place in the picture is where the transform puts it.
        for (u, v) in [(0.0, 0.0), (3.0, 1.0)] {
            let (a, b) = (-v + 1.0, u);
            let p = (DVec3::NEG_X * a + DVec3::Y * b) * INCH;
            assert!(uv.at(p).distance(DVec2::new(u, v) * INCH) < 1e-12);
        }
        assert_eq!(lie(None, DVec3::X, &square()), (None, true));
        assert!(lie(None, DVec3::NEG_Z, &square()).0.unwrap().at(DVec3::X).distance(DVec2::NEG_X) < 1e-12);
        assert_eq!(lie(Some(&[0.0; 9]), DVec3::X, &square()), (None, false));
        assert_eq!(lie(Some(&[f64::NAN; 9]), DVec3::X, &square()), (None, false));
        // In perspective it is right at corners at least.
        let t = [1.0, 0.0, 0.01, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let (uv, exact) = lie(Some(&t), DVec3::Z, &square());
        let side = 1.0 / INCH;
        assert!(!exact && uv.unwrap().at(DVec3::X).distance(DVec2::X / (1.0 - 0.01 * side)) < 1e-9);
    }

    #[test]
    fn a_tinted_picture_has_the_colour_asked_for() {
        let mut p = [200, 40, 40, 255, 160, 90, 80, 9].repeat(8);
        recolour(&mut p, [40, 60, 200], true);
        assert!(p.chunks_exact(4).all(|p| p[2] > p[0] && p[2] > p[1]) && p[7] == 9);
        for c in [[0.2, 0.5, 0.9], [0.9, 0.1, 0.3], [0.4, 0.4, 0.4]] {
            assert!(rgb(hls(c)).iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-5));
        }
        // Grey stays grey, as light as asked for.
        let mut p = [90, 90, 90, 255].repeat(4);
        recolour(&mut p, [180, 180, 180], false);
        assert_eq!(p[..4], [180, 180, 180, 255]);
        recolour(&mut [], [0; 3], false);
    }
}
