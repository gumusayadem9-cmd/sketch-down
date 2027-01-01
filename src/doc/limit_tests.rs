//! What a file must not be able to do, and what a change of axes must not change.

use super::tests::{add_box, set};
use super::*;
use crate::material::{Uv, stock};
use glam::DQuat;

/// A document of definitions that each hold `copies` of the next.
fn nested(depth: usize, copies: usize) -> String {
    let xf = "[1,0,0,0,1,0,0,0,1,0,0,0]";
    let model = serde_json::to_string(&Model::default()).unwrap();
    let defs: Vec<String> = (0..depth)
        .map(|i| {
            let n = if i + 1 < depth { copies } else { 0 };
            let insts = vec![format!("{{\"def\":{},\"xf\":{xf}}}", i + 1); n].join(",");
            format!("{{\"name\":\"\",\"component\":false,\"model\":{model},\"insts\":[{insts}]}}")
        })
        .collect();
    format!("{{\"version\":3,\"defs\":[{}]}}", defs.join(","))
}

#[test]
fn files_nested_without_end_are_refused() {
    assert_eq!(Doc::from_json(&nested(100, 1)).unwrap().flat().len(), 100);
    assert_eq!(Doc::from_json(&nested(10, 2)).unwrap().flat().len(), 1023);
    // Visiting the first would overflow the stack, the second would never end.
    assert!(Doc::from_json(&nested(20_000, 1)).is_err());
    assert!(Doc::from_json(&nested(60, 2)).is_err());
}

#[test]
fn endless_coordinates_are_refused() {
    let s = covered(false).to_json().unwrap();
    assert!(Doc::from_json(&s).is_ok());
    assert!(Doc::from_json(&s.replace("[2.0,1.0,1.0]", "[1e300,1.0,1.0]")).is_err());
    // They used to end the program.
    let p = |x: f64, y: f64| glam::DVec2::new(x, y);
    let far = f64::INFINITY;
    assert!(crate::geom::triangulate(&[vec![p(far, 0.), p(far, 1.), p(far, 2.), p(far, 3.), p(far, 4.)]]).is_empty());
    assert!(crate::geom::triangulate(&[vec![p(f64::NAN, 0.); 5]]).is_empty());
}

/// Where the picture on each face is, at a point of the face in the world.
fn pictures(d: &Doc) -> Vec<(DVec3, glam::DVec2)> {
    let mut v = vec![];
    for (m, xf) in d.flat() {
        for (_, f) in m.faces() {
            let p = m.v(f.loops[0][0]);
            let uv = f.color.front.unwrap().uv().unwrap_or_else(|| Uv::aligned(f.n));
            v.push((xf.transform_point3(p), uv.at(p)));
        }
    }
    v
}
fn same_pictures(a: &[(DVec3, glam::DVec2)], b: &[(DVec3, glam::DVec2)]) {
    for (x, y) in a.iter().zip(b) {
        assert!(x.0.distance(y.0) < 1e-6 && x.1.distance(y.1) < 1e-6, "{x:?} {y:?}");
    }
}
/// A box that is covered with a picture.
fn covered(placed: bool) -> Doc {
    let mut d = Doc::default();
    add_box(&mut d, 1.0);
    let p = stock::all().iter().find(|m| m.texture.is_some()).map(|m| Paint::of(m.id)).unwrap();
    d.bring(p);
    let all: Vec<u32> = d.model.faces().map(|f| f.0).collect();
    all.into_iter().for_each(|f| d.model.paint(f, Some(p)));
    if placed {
        d.model.pin(|_| true);
    }
    d
}

#[test]
fn pictures_stay_when_the_axes_move() {
    let a = DAffine3::from_rotation_translation(DQuat::from_rotation_z(0.4), DVec3::new(0.3, 0.2, 0.7));
    for placed in [true, false] {
        let mut d = covered(placed);
        let before = pictures(&d);
        d.set_axes(&a);
        same_pictures(&before, &pictures(&d));
    }
}

#[test]
fn pictures_stay_when_a_group_is_made() {
    for placed in [true, false] {
        let mut d = covered(placed);
        d.model.translate(&d.model.verts().map(|v| v.0).collect(), DVec3::new(0.13, 0.27, 0.0));
        let before = pictures(&d);
        let faces = d.model.faces().map(|f| f.0).collect();
        d.make_group(&faces, &set([]), &set([]), false, "G").unwrap();
        same_pictures(&before, &pictures(&d));
    }
}
