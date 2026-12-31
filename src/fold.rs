//! Which ways part of a model can move without bending the faces it is attached to.

use crate::geom::EPS;
use crate::model::Model;
use glam::DVec3;
use std::collections::HashSet;

/// Normals of the faces that stay flat only when `held` moves within them. Faces that
/// can follow by tilting are not among them.
pub fn limits(m: &Model, held: &HashSet<u32>) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = vec![];
    for (_, f) in m.faces() {
        let (moved, fixed): (Vec<u32>, Vec<u32>) = f.loops.iter().flatten().partition(|v| held.contains(v));
        if moved.is_empty() || fixed.is_empty() {
            continue;
        }
        let tilts = match (extent(m, &moved), extent(m, &fixed)) {
            (Extent::Plane, _) | (_, Extent::Plane) => false,
            (Extent::Line(u), Extent::Line(v)) => u.cross(v).length() < 1e-6,
            _ => true,
        };
        if !tilts {
            out.push(f.n);
        }
    }
    out
}

/// Orthonormal directions spanning the given normals.
pub fn span(normals: &[DVec3]) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = vec![];
    for &n in normals {
        let rest = out.iter().fold(n, |r, q| r - *q * r.dot(*q));
        if rest.length() > 1e-5 {
            out.push(rest.normalize());
        }
    }
    out
}

enum Extent {
    Point,
    Line(DVec3),
    Plane,
}

fn extent(m: &Model, v: &[u32]) -> Extent {
    let o = m.v(v[0]);
    let far = v.iter().map(|&v| m.v(v) - o).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let Some(d) = far.and_then(DVec3::try_normalize) else { return Extent::Point };
    if v.iter().any(|&v| (m.v(v) - o).cross(d).length() > EPS) { Extent::Plane } else { Extent::Line(d) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    fn cube() -> Model {
        let mut m = Model::default();
        let p = [dvec3(0., 0., 0.), dvec3(2., 0., 0.), dvec3(2., 2., 0.), dvec3(0., 2., 0.)];
        m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0);
        m
    }
    fn at(m: &Model, f: impl Fn(DVec3) -> bool) -> HashSet<u32> {
        m.verts().filter(|v| f(v.1)).map(|v| v.0).collect()
    }
    fn free(m: &Model, held: &HashSet<u32>) -> Vec<DVec3> {
        span(&limits(m, held))
    }

    #[test]
    fn a_box() {
        let m = cube();
        assert!(free(&m, &at(&m, |_| true)).is_empty());
        // A whole side shears its neighbours without bending any.
        assert!(free(&m, &at(&m, |p| p.z > 1.)).is_empty());
        // An edge cannot move along itself, a corner cannot move at all.
        let edge = free(&m, &at(&m, |p| p.z > 1. && p.x > 1.));
        assert!(edge.len() == 1 && edge[0].cross(DVec3::Y).length() < 1e-9);
        assert_eq!(free(&m, &at(&m, |p| p.min_element() > 1.)).len(), 3);
    }

    #[test]
    fn a_ridge_rises() {
        let mut m = cube();
        m.draw(&[(dvec3(1., 0., 2.), dvec3(1., 2., 2.))], false);
        let ridge = at(&m, |p| p.x == 1.);
        let l = free(&m, &ridge);
        assert!(l.len() == 1 && l[0].cross(DVec3::Y).length() < 1e-9);
        m.translate(&ridge, DVec3::Z);
        assert_eq!((m.faces().count(), m.volume().unwrap().round()), (7, 10.0));
    }

    #[test]
    fn a_window_stays_in_its_wall() {
        let mut m = cube();
        let p = [dvec3(0.5, 0.5, 2.), dvec3(1.5, 0.5, 2.), dvec3(1.5, 1.5, 2.), dvec3(0.5, 1.5, 2.)];
        m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let l = free(&m, &at(&m, |v| p.contains(&v)));
        assert!(l.len() == 1 && l[0].cross(DVec3::Z).length() < 1e-9);
    }
}
