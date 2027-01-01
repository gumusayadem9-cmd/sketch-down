//! Every transform on a closed solid: plain, and inside a turned, unevenly scaled and mirrored group.

use super::{ToolInfo, flip, move_tool, offset, rotate, scale};
use crate::app::App;
use crate::app::snap::Kind;
use crate::app::tests::{cube, near, size, skewed};
use crate::camera::Projection;
use crate::doc::Doc;
use crate::render::Item;
use eframe::egui::Context;
use glam::{DAffine3, DVec3, dvec3};
use std::collections::HashSet;

impl App {
    fn tap_ctrl(&mut self) {
        self.with_tool(|t, app| t.ctrl(app));
    }
    fn with(&mut self, info: &'static ToolInfo) {
        self.set_tool(info);
    }
}

/// Closed everywhere, every face outward, and the given volume in the world.
fn solid(app: &App, volume: f64) {
    for (m, _) in app.doc.flat() {
        if m.is_empty() {
            continue;
        }
        let v = m.volume().expect("closed");
        let tris = m.faces().flat_map(|(_, f)| m.triangles(f)).map(|t| t.map(|v| m.v(v)));
        near(tris.map(|[a, b, c]| a.dot(b.cross(c))).sum::<f64>() / 6.0, v);
        assert!(m.faces().all(|(_, f)| m.area(f) > 0.0), "contour and normal disagree");
    }
    near(app.world_volume(), volume);
}
/// World positions of all corners of the active model.
fn corners(app: &App) -> Vec<DVec3> {
    app.doc.model.verts().map(|(_, p)| app.frame().world(p)).collect()
}
/// The box, and the box within the skewed group, everything selected, in perspective and in
/// parallel projection. With the volume in the world.
fn both() -> Vec<(App, f64)> {
    let make = |parallel: bool| {
        let (mut a, mut b) = (cube(), skewed());
        b.open_group(0);
        for app in [&mut a, &mut b] {
            app.select_all();
            if parallel {
                app.set_projection(Projection::Parallel);
            }
        }
        [(a, 8.0), (b, 6.0)]
    };
    [false, true].into_iter().flat_map(make).collect()
}
/// The box as a group within the skewed group, selected.
fn nested() -> App {
    let mut a = skewed();
    a.open_group(0);
    a.select_all();
    a.make_group(false);
    a
}
fn undone(app: &mut App, steps: usize, before: &[DVec3]) {
    assert_eq!(app.undo.len(), steps + 1, "one step");
    app.step(true);
    assert_eq!(corners(app), before);
    app.step(false);
}

// ---- rotate ------------------------------------------------------------------------------

/// Starts turning about the group's Z axis through a corner.
fn start_turn(app: &mut App) {
    app.with(&rotate::INFO);
    app.lock = Some(2);
    app.click(dvec3(0., 0., 2.));
    app.lock = Some(2);
    app.click(dvec3(2., 0., 2.));
    app.hover(dvec3(1.5, 1.2, 2.));
}

#[test]
fn turning() {
    for (mut app, volume) in both() {
        let (before, n) = (corners(&app), app.undo.len());
        start_turn(&mut app);
        assert_ne!(corners(&app), before, "live preview");
        app.measure("30", dvec3(1., 1., 2.));
        let axis = app.frame().vector(DVec3::Z).normalize();
        let pivot = app.frame().world(dvec3(0., 0., 2.));
        let mut angle = 30f64;
        for text in ["", "90", "-45", "3:12"] {
            if !text.is_empty() {
                app.measure(text, dvec3(1., 1., 2.));
                angle = if text == "3:12" { -(0.25f64.atan().to_degrees()) } else { text.parse::<f64>().unwrap() * if angle < 0.0 { -1.0 } else { 1.0 } };
            }
            assert!(app.note.is_empty(), "{text}: {}", app.note);
            solid(&app, volume);
            // Rigid in the world, about the right line, by the right angle.
            for (a, b) in before.iter().zip(corners(&app)) {
                near((*a - pivot).dot(axis), (b - pivot).dot(axis));
                let flat = |p: DVec3| (p - pivot) - axis * (p - pivot).dot(axis);
                let (a, b) = (flat(*a), flat(b));
                near(a.length(), b.length());
                if a.length() > 0.1 {
                    near(a.angle_between(b).to_degrees(), angle.abs());
                }
            }
        }
        assert_eq!(app.sel.len(), 18, "still selected");
        undone(&mut app, n, &before);
    }
}

#[test]
fn turning_a_group_keeps_its_content() {
    let mut app = nested();
    let inner = app.doc.insts[0];
    app.with(&rotate::INFO);
    app.lock = Some(0);
    app.click(dvec3(0., 0., 2.));
    app.lock = Some(0);
    app.click(dvec3(0., 2., 2.));
    app.hover(dvec3(0., 1.5, 2.5));
    app.measure("40", dvec3(1., 1., 2.));
    solid(&app, 6.0);
    assert_eq!(app.doc.insts[0].def, inner.def);
    assert_ne!(app.doc.insts[0].xf, inner.xf);
    // Turned back, everything is where it was.
    let w = app.doc.xf();
    let axis = w.transform_vector3(DVec3::X).normalize();
    let c = DAffine3::from_translation(w.transform_point3(dvec3(0., 0., 2.)));
    let ok = [40f64, -40.0].into_iter().any(|a| {
        let r = c * DAffine3::from_axis_angle(axis, a.to_radians()) * c.inverse();
        (w.inverse() * r * w * app.doc.insts[0].xf).abs_diff_eq(inner.xf, 1e-9)
    });
    assert!(ok);
}

#[test]
fn turned_copies_and_rings() {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    app.with(&rotate::INFO);
    let c = dvec3(0., 0., 0.);
    app.tap_ctrl();
    let e = app.at(c);
    app.lock = Some(2);
    app.pointer_down(&e);
    app.pointer_up(e, 1);
    app.lock = Some(2);
    app.click(dvec3(2., 0., 0.));
    app.hover(dvec3(-1., 3., 0.));
    app.measure("60", dvec3(-1., 3., 0.));
    assert_eq!(app.doc.insts.len(), 2);
    // Six steps of 60° end on the original, which is not doubled.
    for (text, n) in [("5x", 6), ("6x", 6), ("8*", 6), ("2x", 3), ("/3", 4), ("360", 3), ("/6", 6), ("/12", 12), ("90", 13)] {
        app.measure(text, dvec3(-1., 3., 0.));
        assert!(app.note.is_empty(), "{text}: {}", app.note);
        assert_eq!(app.doc.insts.len(), n, "{text}");
        solid(&app, 8.0 * n as f64);
    }
    app.step(true);
    assert_eq!(app.doc.insts.len(), 1);
}

#[test]
fn an_axis_can_be_dragged_out() {
    for (mut app, volume) in both() {
        app.with(&rotate::INFO);
        // Along the top edge from its first corner; the box then tips over about that edge.
        let (a, b) = (dvec3(0., 0., 2.), dvec3(2., 0., 2.));
        app.hover(a);
        let e = app.at(a);
        app.pointer_down(&e);
        app.hover(b);
        let mut e = app.at(b);
        e.dragged = true;
        app.pointer_up(e, 1);
        assert!(app.tool().busy());
        app.click(dvec3(0., 0., 0.));
        app.hover(dvec3(0., -1., 0.3));
        app.measure("90", dvec3(0., -1., 0.));
        solid(&app, volume);
        let m = &app.doc.model;
        assert!([a, b].iter().all(|p| m.verts().any(|(_, q)| q.distance(*p) < 1e-6)), "the edge stays");
        app.cancel();
    }
}

#[test]
fn ticks_near_the_dial_only() {
    let mut app = cube();
    app.select_all();
    start_turn(&mut app);
    let angle = |app: &App| {
        let m = app.doc.model.verts().map(|(_, p)| p).find(|p| p.length() > 1.9 && (p.truncate().length() - 2.0).abs() < 1e-9).unwrap();
        m.y.atan2(m.x).to_degrees().rem_euclid(90.0)
    };
    let c = app.project(dvec3(0., 0., 2.)).unwrap();
    let mut seen = HashSet::new();
    for k in 0..12 {
        let a = 0.2 + k as f32 * 0.31;
        for (r, step) in [(40.0, 15.0), (300.0, 0.1)] {
            let e = app.pointer(c + eframe::egui::vec2(a.cos(), a.sin()) * r, Default::default());
            if matches!(e.snap.kind, Kind::End | Kind::Mid) {
                continue;
            }
            app.pointer_moved(&e);
            app.rebuild();
            let t = angle(&app) / step;
            assert!((t - t.round()).abs() < 1e-6, "{r}: {t}");
            seen.insert((angle(&app) * 10.0).round() as i64);
        }
    }
    assert!(seen.len() > 8);
}

// ---- scale -------------------------------------------------------------------------------

/// Clicks a grip of the box around 0..2.
fn grip(app: &mut App, p: DVec3) {
    app.with(&scale::INFO);
    app.click(p);
    assert!(app.tool().busy(), "no grip at {p}");
}

#[test]
fn scaling_factors_and_sizes() {
    for (mut app, volume) in both() {
        let (before, n) = (corners(&app), app.undo.len());
        let f = app.frame();
        // The top's middle: one direction, the bottom stays.
        grip(&mut app, dvec3(1., 1., 2.));
        app.measure("1.5", dvec3(1., 1., 2.));
        solid(&app, volume * 1.5);
        near(size(&app).z, 3.0);
        near(app.doc.model.bounds().unwrap().0.z, 0.0);
        for (text, z) in [("2", 4.0), ("0,5", 1.0), ("-1", 2.0), ("300cm", 3.0 / f.len(DVec3::Z)), ("-0.6m", 0.6 / f.len(DVec3::Z))] {
            app.measure(text, dvec3(1., 1., 0.));
            assert!(app.note.is_empty(), "{text}");
            near(size(&app).z, z);
            solid(&app, volume * z / 2.0);
            let (lo, hi) = app.doc.model.bounds().unwrap();
            near(if text.starts_with('-') { hi.z } else { lo.z }, 0.0);
        }
        // Nothing collapses, and one value too many is not guessed at.
        for text in ["0", "0.0001", "2;3", "1x", "0m", "99999"] {
            app.measure(text, dvec3(1., 1., 0.));
            assert!(!app.note.is_empty(), "{text}");
            solid(&app, volume * 0.3 / f.len(DVec3::Z));
            app.note.clear();
        }
        undone(&mut app, n, &before);
    }
}

#[test]
fn scaling_by_edges_and_corners() {
    for (mut app, volume) in both() {
        let far = dvec3(2., 2., 2.);
        grip(&mut app, far);
        app.measure("2", far);
        solid(&app, volume * 8.0);
        assert_eq!(app.doc.model.bounds().unwrap().0, DVec3::ZERO);
        app.measure("2;0.5;3", far);
        assert!(size(&app).distance(dvec3(4., 1., 6.)) < 1e-9);
        solid(&app, volume * 3.0);
        app.measure("-1", far);
        assert!(app.doc.model.bounds().unwrap().1.length() < 1e-9);
        solid(&app, volume);
        app.step(true);
        // An edge: both its directions, together or apart.
        app.select_all();
        let edge = dvec3(2., 1., 2.);
        grip(&mut app, edge);
        app.measure("1.5", edge);
        assert!(size(&app).distance(dvec3(3., 2., 3.)) < 1e-9);
        app.measure("2;-0.5", edge);
        assert!(size(&app).distance(dvec3(4., 2., 1.)) < 1e-9);
        solid(&app, volume);
        app.step(true);
        // About the centre, and evenly by the side.
        app.select_all();
        grip(&mut app, dvec3(1., 1., 2.));
        app.tap_ctrl();
        app.with_tool(|t, app| t.shift(app));
        app.hover(dvec3(1., 1., 2.3));
        app.measure("0.5", dvec3(1., 1., 2.));
        solid(&app, volume / 8.0);
        let (lo, hi) = app.doc.model.bounds().unwrap();
        assert!(lo.distance(DVec3::splat(0.5)) + hi.distance(DVec3::splat(1.5)) < 1e-9);
    }
}

#[test]
fn dragging_a_grip() {
    for (mut app, volume) in both() {
        let top = dvec3(1., 1., 2.);
        grip(&mut app, top);
        app.hover(dvec3(1., 1., 3.02));
        near(size(&app).z, 3.0); // drawn to the half
        app.hover(dvec3(1., 1., 2.61));
        assert!((size(&app).z - 2.61).abs() < 0.011);
        // Across the bottom, which mirrors; exactly on it nothing is lost.
        app.hover(dvec3(1., 1., -1.02));
        solid(&app, volume / 2.0);
        app.hover(dvec3(1., 1., 0.0));
        assert!(app.doc.model.volume().unwrap() > 1e-4);
        app.cancel();
        solid(&app, volume);
        // Dragged by the mouse in one go.
        let (e, mut to) = (app.at(top), app.at(dvec3(1., 1., 4.)));
        app.pointer_down(&e);
        app.pointer_moved(&to);
        to.dragged = true;
        app.pointer_up(to, 1);
        assert!(!app.tool().busy());
        solid(&app, volume * 2.0);
    }
}

#[test]
fn an_instance_is_scaled_along_its_own_axes() {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    let turn = DAffine3::from_rotation_z(0.5) * DAffine3::from_rotation_x(0.3);
    app.edit_doc(|d| d.transform_insts(&HashSet::from([0]), &turn));
    app.fit();
    app.with(&scale::INFO);
    let top = turn.transform_point3(dvec3(1., 1., 2.));
    app.click(top);
    app.measure("5m", top);
    let xf = app.doc.insts[0].xf;
    near(xf.matrix3.z_axis.length(), 2.5);
    assert!(xf.matrix3.z_axis.normalize().distance(turn.matrix3.z_axis) < 1e-9, "no shear");
    solid(&app, 20.0);
    app.measure("-1", top);
    solid(&app, 8.0);
    assert!(app.doc.insts[0].xf.matrix3.determinant() < 0.0);
}

#[test]
fn flat_and_straight_things_have_fewer_grips() {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("2;2", dvec3(1., 1., 0.));
    app.select_all();
    let grips = |app: &App| crate::app::cage::Cage::of(app, &app.sel, false).unwrap().grips().len() - 1;
    assert_eq!(grips(&app), 8);
    grip(&mut app, dvec3(2., 2., 0.));
    app.measure("-2", dvec3(1., 1., 0.));
    let f = app.doc.model.faces().next().unwrap().1;
    near(app.doc.model.area(f), 16.0);
    assert!(f.n.z > 0.9, "a flat face keeps its side");
    app.step(true);
    app.select_all();
    grip(&mut app, dvec3(2., 1., 0.));
    app.measure("3m", dvec3(1., 1., 0.));
    assert!(size(&app).distance(dvec3(3., 2., 0.)) < 1e-9);
    app.set_tool(&super::select::INFO);
    let e = app.doc.model.edges().find(|(_, e)| app.doc.model.v(e.a).y == 0. && app.doc.model.v(e.b).y == 0.).unwrap().0;
    app.sel = HashSet::from([Item::Edge(e)]);
    assert_eq!(grips(&app), 2);
}

// ---- flip --------------------------------------------------------------------------------

#[test]
fn mirroring() {
    for (mut app, volume) in both() {
        let (before, n) = (corners(&app), app.undo.len());
        app.with(&flip::INFO);
        // The corner of a plane stands out from the box.
        app.click(dvec3(1., 2.1, 2.1));
        solid(&app, volume);
        assert_eq!(app.sel.len(), 18);
        assert_eq!(app.undo.len(), n + 1);
        assert!(size(&app).distance(DVec3::splat(2.)) < 1e-9);
        app.step(true);
        assert_eq!(corners(&app), before);
        // An arrow key does the same, with a copy that lands beside the original.
        app.select_all();
        app.with(&flip::INFO);
        app.tap_ctrl();
        let from = app.at(dvec3(1., 2.1, 2.1));
        app.pointer_down(&from);
        app.hover(dvec3(3., 2.1, 2.1));
        let mut to = app.at(dvec3(3., 2.1, 2.1));
        to.dragged = true;
        app.pointer_up(to, 1);
        assert!(size(&app).x > 5.0);
        solid(&app, 2.0 * volume);
        app.step(true);
        app.select_all();
        app.with(&flip::INFO);
        assert!(app.with_tool(|t, app| t.arrow(app, 2)));
        solid(&app, volume);
        assert_eq!(app.lock, None);
    }
}

#[test]
fn mirroring_an_instance_at_a_face() {
    let mut app = nested();
    // A wall beside it, in the group's own coordinates.
    let (w, h) = (4.0, 2.0);
    let p = [dvec3(w, 0., 0.), dvec3(w, 2., 0.), dvec3(w, 2., h), dvec3(w, 0., h)];
    app.edit(|m| m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false));
    app.fit();
    app.sel = HashSet::from([Item::Inst(0)]);
    app.with(&flip::INFO);
    // Looked at from the far side, so that nothing covers it.
    app.camera.yaw += 2.6;
    app.fit();
    let before = app.doc.insts[0].xf;
    let from = app.at(dvec3(w, 1.1, 0.9));
    if app.face_at(from.pos).is_none() {
        app.camera.yaw += 1.2;
        app.fit();
    }
    app.click(dvec3(w, 1.1, 0.9));
    let after = app.doc.insts[0].xf;
    assert_ne!(before, after);
    // A true reflection in the world: the face's plane is halfway.
    let f = app.frame();
    let n = f.normal(DVec3::X);
    for c in [DVec3::ZERO, dvec3(2., 1., 0.5)] {
        let (a, b) = (f.world(before.transform_point3(c)), f.world(after.transform_point3(c)));
        near(((a + b) * 0.5 - f.world(p[0])).dot(n), 0.0);
        assert!((b - a).cross(n).length() < 1e-9);
    }
    near(app.world_volume(), 6.0);
}

// ---- move --------------------------------------------------------------------------------

/// Copies the group in `app` along X by `x`.
fn copied(app: &mut App, x: f64) {
    app.with(&move_tool::INFO);
    app.click(dvec3(0., 0., 2.));
    assert!(app.tool().busy());
    app.tap_ctrl();
    app.lock = Some(0);
    app.hover(dvec3(x, 0., 2.));
    app.click(dvec3(x, 0., 2.));
}
fn along_x(app: &App) -> Vec<i64> {
    let mut v: Vec<i64> = app.doc.insts.iter().map(|i| (i.xf.translation.x * 1000.0).round() as i64).collect();
    v.sort_unstable();
    v
}

#[test]
fn rows_of_copies() {
    let mut app = nested();
    copied(&mut app, 3.0);
    let n = app.undo.len();
    // The group's X is squeezed to half: a distance of 2 is 4 of its own units.
    for (text, want) in [
        ("2", vec![0, 4000]),
        ("4x", vec![0, 4000, 8000, 12000, 16000]),
        ("/4", vec![0, 1000, 2000, 3000, 4000]),
        ("4", vec![0, 2000, 4000, 6000, 8000]),
        ("*2", vec![0, 8000, 16000]),
        ("-1", vec![-4000, -2000, 0]),
        ("1/", vec![-2000, 0]),
    ] {
        app.measure(text, dvec3(1., 1., 2.));
        assert!(app.note.is_empty(), "{text}: {}", app.note);
        assert_eq!(along_x(&app), want, "{text}");
        near(app.world_volume(), 6.0 * want.len() as f64);
        assert_eq!(app.undo.len(), n);
    }
    app.step(true);
    assert_eq!(app.doc.insts.len(), 1);

    // Plain geometry as well; touching copies share their walls.
    let mut app = cube();
    app.select_all();
    copied(&mut app, 3.0);
    app.measure("3x", dvec3(1., 1., 2.));
    solid(&app, 32.0);
    assert_eq!(app.sel.len(), 18, "the last copy is selected");
    app.measure("2", dvec3(1., 1., 2.));
    assert!((size(&app).x, app.doc.model.faces().count()) == (8.0, 4 * 5 + 1));
    // Without a copy there is nothing to repeat.
    let mut app = cube();
    app.select_all();
    app.with(&move_tool::INFO);
    app.click(dvec3(0., 0., 2.));
    app.lock = Some(0);
    app.hover(dvec3(1., 0., 2.));
    app.click(dvec3(1., 0., 2.));
    app.measure("3x", dvec3(1., 1., 2.));
    assert!(!app.note.is_empty());
    solid(&app, 8.0);
}

#[test]
fn moving_to_coordinates() {
    let mut app = nested();
    app.with(&move_tool::INFO);
    let from = dvec3(0., 0., 2.);
    app.click(from);
    app.hover(dvec3(1., 1., 2.));
    // World lengths along the group's axes, which are scaled 0.5, 1 and 1.5 times.
    app.measure("[1;2;3]", from);
    let at = |app: &App| app.doc.insts[0].xf.translation;
    assert!(at(&app).distance(dvec3(2., 2., 2.) - from) < 1e-9);
    app.measure("<1,2,3>", from);
    assert!(at(&app).distance(dvec3(2., 2., 2.)) < 1e-9);
    app.measure("[0;0", from);
    assert!(!app.note.is_empty());
    assert!(at(&app).distance(dvec3(2., 2., 2.)) < 1e-9);
}

#[test]
fn stamping_copies() {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    app.with(&move_tool::INFO);
    app.tap_ctrl();
    app.tap_ctrl();
    app.click(dvec3(0., 0., 0.));
    for p in [dvec3(3., 0., 0.), dvec3(0., 3., 0.), dvec3(3., 3., 0.)] {
        app.click(p);
        assert!(app.tool().busy());
    }
    app.cancel();
    assert_eq!((app.doc.insts.len(), app.undo.len()), (4, 6));
    solid(&app, 32.0);
}

#[test]
fn faces_stay_flat_unless_folding_is_asked_for() {
    let mut app = cube();
    app.edit(|m| m.draw(&[(dvec3(1., 0., 2.), dvec3(1., 2., 2.))], false));
    app.with(&move_tool::INFO);
    let ridge = dvec3(1., 0.6, 2.);
    app.sel = app.doc.model.edges().filter(|(_, e)| [e.a, e.b].iter().all(|&v| app.doc.model.v(v).x == 1.)).map(|e| Item::Edge(e.0)).collect();
    assert_eq!(app.sel.len(), 1);
    app.click(ridge);
    app.hover(dvec3(1., 1.4, 3.));
    assert_eq!(app.doc.model.faces().count(), 7, "nothing folded");
    assert!(app.doc.model.verts().filter(|v| v.1.x > 0.1 && v.1.x < 1.9).all(|v| v.1.y == 0. || v.1.y == 2.));
    app.with_tool(|t, app| t.alt(app));
    app.hover(dvec3(1., 1.5, 3.));
    assert!(app.doc.model.faces().count() > 7, "folded");
    app.cancel();
    solid(&app, 8.0);
}

#[test]
fn box_grips_and_handles() {
    for p in [Projection::Perspective, Projection::Parallel] {
        let mut app = nested();
        app.set_projection(p);
        use_grips(app);
    }
}
fn use_grips(mut app: App) {
    app.sel.clear();
    app.with(&move_tool::INFO);
    // Hovering is enough for the box to offer them.
    app.hover(dvec3(1., 1., 2.));
    let e = app.at(dvec3(1., 1.6, 2.));
    let before = app.doc.insts[0].xf;
    app.pointer_down(&e);
    app.pointer_up(e, 1);
    assert!(app.tool().busy());
    app.hover(dvec3(1.6, 1., 2.));
    app.measure("90", dvec3(1., 1., 2.));
    assert!(app.tool_is(&move_tool::INFO) && !app.tool().busy());
    let after = app.doc.insts[0].xf;
    assert_ne!(before, after);
    let f = app.frame();
    let mid = dvec3(1., 1., 1.);
    let axis = f.vector(DVec3::Z).normalize();
    let line = |p: DVec3| f.world(p) - axis * f.world(p).dot(axis);
    assert!(line(after.transform_point3(mid)).distance(line(before.transform_point3(mid))) < 1e-9, "about the middle");
    solid(&app, 6.0);
    app.measure("-90", dvec3(1., 1., 2.));
    assert_ne!(app.doc.insts[0].xf, after);
    app.step(true);
    assert_eq!(app.doc.insts[0].xf, before);
}

// ---- offset ------------------------------------------------------------------------------

/// World areas of the faces lying in the plane z = `z` of the active model, small ones first.
fn areas(app: &App, z: f64) -> Vec<f64> {
    let m = &app.doc.model;
    let flat = m.faces().filter(|(_, f)| f.loops[0].iter().all(|&v| (m.v(v).z - z).abs() < 1e-6));
    let mut a: Vec<f64> = flat.map(|(_, f)| app.frame().area(f.n, m.area(f))).collect();
    a.sort_by(f64::total_cmp);
    a
}
fn same(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
    a.iter().zip(b).for_each(|(a, b)| near(*a, *b));
}

#[test]
fn offsetting_a_face() {
    for (mut app, volume) in both() {
        app.sel.clear();
        // The top is 2 × 2, or 1 × 2 in the squeezed group.
        let (w, h) = (app.frame().len(DVec3::X) * 2.0, app.frame().len(DVec3::Y) * 2.0);
        let (n, before) = (app.undo.len(), corners(&app));
        let p = dvec3(1.7, 1.2, 2.);
        app.with(&offset::INFO);
        app.click(p);
        app.hover(dvec3(1.5, 1.2, 2.));
        assert_eq!(app.undo.len(), n);
        app.measure("0.2", p);
        let ring = |d: f64| {
            let inner = (w - 2.0 * d) * (h - 2.0 * d);
            let mut v = vec![inner, w * h - inner];
            v.sort_by(f64::total_cmp);
            v
        };
        same(&areas(&app, 2.0), &ring(0.2));
        solid(&app, volume);
        for d in [0.1, 0.45, 0.3] {
            app.measure(&d.to_string(), p);
            assert!(app.note.is_empty());
            same(&areas(&app, 2.0), &ring(d));
        }
        // Too far: nothing would be left, so the last one stays.
        app.measure("2", p);
        assert!(!app.note.is_empty());
        same(&areas(&app, 2.0), &ring(0.3));
        solid(&app, volume);
        // Outwards, which adds a ring that hangs on the solid.
        app.measure("-0.5", p);
        same(&areas(&app, 2.0), &{
            let mut v = vec![w * h, (w + 1.0) * (h + 1.0) - w * h];
            v.sort_by(f64::total_cmp);
            v
        });
        app.measure("0.25", p);
        undone(&mut app, n, &before);
        app.step(true);
        // The next face, by double click.
        app.clicks(dvec3(1.1, 1.1, 2.), 1);
        app.clicks(dvec3(1.1, 1.1, 2.), 2);
        assert_eq!(app.undo.len(), n + 1);
        near(areas(&app, 2.0).iter().sum(), (w + 0.5) * (h + 0.5));
        app.step(true);
        solid(&app, volume);
    }
}

#[test]
fn an_offset_face_can_be_pulled() {
    let mut app = cube();
    app.with(&offset::INFO);
    let p = dvec3(0.7, 1.2, 2.);
    app.click(p);
    app.measure("0.5", p);
    app.keys_typed("p");
    app.click(p);
    app.measure("-1", p);
    solid(&app, 7.0);
}

#[test]
fn offsetting_circles_and_holes() {
    for (mut app, _) in both() {
        app.sel.clear();
        app.keys_typed("c");
        let c = dvec3(1., 1., 2.);
        app.click(c);
        app.measure("0.3", c + DVec3::X * 0.4);
        let disc = 12.0 * 0.09 * (15f64).to_radians().sin();
        let top = app.frame().area(DVec3::Z, 4.0);
        same(&areas(&app, 2.0), &[disc, top - disc]);
        app.with(&offset::INFO);
        let curves = |app: &App| app.doc.model.edges().filter(|e| e.1.curve).count();
        assert_eq!(curves(&app), 24);
        // From the disc inwards: still a circle.
        app.click(c + DVec3::X * 0.02);
        app.measure("0.1", c);
        assert_eq!(curves(&app), 48);
        assert_eq!(areas(&app, 2.0).len(), 3);
        app.step(true);
        // From the face around it: its hole grows, being the nearer outline.
        let f = app.frame();
        let beside = c + f.along(DVec3::Y, 0.36).unwrap();
        app.click(beside);
        app.measure("0.1", beside);
        assert_eq!(curves(&app), 48);
        let k = 1.0 + 0.1 / (0.3 * (7.5f64).to_radians().cos());
        let grown = disc * k * k;
        let mut want = vec![disc, grown - disc, top - grown];
        want.sort_by(f64::total_cmp);
        same(&areas(&app, 2.0), &want);
    }
}

#[test]
fn offsetting_edges() {
    for (mut app, _) in both() {
        let m = &app.doc.model;
        let top = |v: u32| m.v(v).z > 1.9;
        // Two sides of the top as an open chain.
        let pick = |f: &dyn Fn(DVec3) -> bool| -> HashSet<Item> {
            let hit = |e: &crate::model::Edge| top(e.a) && top(e.b) && f((m.v(e.a) + m.v(e.b)) * 0.5);
            m.edges().filter(|(_, e)| hit(e)).map(|(i, _)| Item::Edge(i)).collect()
        };
        let two = pick(&|c| c.y < 0.1 || c.x > 1.9);
        let all = pick(&|_| true);
        assert_eq!((two.len(), all.len()), (2, 4));
        let (w, h) = (app.frame().len(DVec3::X) * 2.0, app.frame().len(DVec3::Y) * 2.0);
        let p = dvec3(1.0, 0.9, 2.);
        app.sel = two;
        app.with(&offset::INFO);
        app.click(dvec3(1., 0., 2.));
        app.hover(p);
        app.measure("0.25", p);
        assert!(app.note.is_empty());
        let l = w * h - (w - 0.25) * (h - 0.25);
        let mut want = vec![l, w * h - l];
        want.sort_by(f64::total_cmp);
        same(&areas(&app, 2.0), &want);
        app.step(true);
        // All four, outwards.
        app.sel = all;
        app.click(dvec3(1., 0., 2.));
        app.hover(dvec3(1., -0.6, 2.));
        app.measure("0.25", p);
        assert_eq!(areas(&app, 2.0).len(), 2);
        near(areas(&app, 2.0).iter().sum(), (w + 0.5) * (h + 0.5));
        // A single edge has no side to go to.
        app.step(true);
        let one = app.doc.model.edges().next().unwrap().0;
        app.sel = HashSet::from([Item::Edge(one)]);
        let n = app.undo.len();
        let sky = app.pointer(eframe::egui::pos2(5., 5.), Default::default());
        app.pointer_down(&sky);
        app.pointer_up(sky, 1);
        assert!(!app.tool().busy());
        app.measure("0.25", p);
        assert_eq!(app.undo.len(), n);
    }
}

// ---- clipboard ---------------------------------------------------------------------------

fn run(app: &mut App, c: &'static crate::app::commands::Command) {
    (c.run)(app, &Context::default());
    app.rebuild();
}

#[test]
fn cut_copy_paste() {
    use crate::app::clipboard::{COPY, CUT, PASTE, PASTE_IN_PLACE};
    for (mut app, volume) in both() {
        let before = corners(&app);
        let n = app.undo.len();
        run(&mut app, &CUT);
        assert!(app.doc.model.is_empty());
        run(&mut app, &PASTE_IN_PLACE);
        solid(&app, volume);
        assert_eq!((app.undo.len(), app.sel.len()), (n + 2, 18));
        let mut after = corners(&app);
        let key = |p: &DVec3| p.to_array().map(|c| (c * 1e6).round() as i64);
        after.sort_by_key(key);
        let mut before = before;
        before.sort_by_key(key);
        assert!(before.iter().zip(&after).all(|(a, b)| a.distance(*b) < 1e-9));
        // Attached to the pointer by its lowest corner.
        run(&mut app, &COPY);
        run(&mut app, &PASTE);
        assert!(app.tool_is(&move_tool::INFO) && app.tool().busy());
        app.click(dvec3(2., 2., 2.));
        assert!(!app.tool().busy());
        near(app.world_volume(), 2.0 * volume);
        assert!(app.doc.model.bounds().unwrap().1.distance(DVec3::splat(4.)) < 1e-6);
        // Backing out leaves no trace.
        run(&mut app, &PASTE);
        app.cancel();
        assert_eq!(app.undo.len(), n + 3);
        near(app.world_volume(), 2.0 * volume);
    }
}

#[test]
fn pasting_into_another_file_and_never_into_itself() {
    use crate::app::clipboard::{COPY, PASTE, PASTE_IN_PLACE};
    let mut app = cube();
    app.select_all();
    app.make_group(true);
    run(&mut app, &COPY);
    app.open_group(0);
    let n = app.undo.len();
    run(&mut app, &PASTE);
    app.click(dvec3(2., 2., 2.));
    assert!(!app.note.is_empty());
    run(&mut app, &PASTE_IN_PLACE);
    assert_eq!((app.doc.insts.len(), app.undo.len()), (0, n));
    app.exit_group();
    run(&mut app, &PASTE);
    app.click(dvec3(3., 0., 0.));
    assert_eq!(app.doc.insts[0].def, app.doc.insts[1].def);
    solid(&app, 16.0);
    // Another document; the clipboard stays.
    app.restore(Doc::default());
    run(&mut app, &PASTE_IN_PLACE);
    run(&mut app, &PASTE);
    app.click(dvec3(-3., 0., 0.));
    assert_eq!(app.doc.components(), [(app.doc.insts[0].def, 2)]);
    solid(&app, 16.0);
    assert!(Doc::from_json(&app.doc.to_json().unwrap()).is_ok());
}
