//! Drives the tools the way the viewport does, without a window.

use super::*;
use crate::geom::Ray;
use crate::model::Model;
use eframe::egui::{Context, Modifiers};
use glam::{DAffine3, DQuat, dvec3};
use tools::{Pointer, TOOLS};

mod interaction;
mod notes;
mod organise;
pub mod pictures;
mod sides;

impl App {
    pub fn headless() -> Self {
        let mut app = Self::with_renderer(None, Settings { unit: Units::default(), ..Settings::default() });
        app.rect = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        app.rebuild();
        app
    }
    /// Shortcut letters, or part of a measurement.
    pub fn keys_typed(&mut self, text: &str) {
        self.text(text, &Context::default());
        self.settle();
    }
    /// Types a measurement and presses Enter, with the pointer over `at`.
    pub fn measure(&mut self, text: &str, at: DVec3) {
        self.keys_typed(text);
        let e = self.at(at);
        self.enter(&e);
        self.settle();
    }
    /// The pointer over a point of the active model.
    pub fn at(&mut self, p: DVec3) -> Pointer {
        self.settle();
        if self.project(p).is_none() {
            // Some camera tools turn away from the model.
            self.fit();
        }
        let pos = self.project(p).expect("point in view");
        self.pointer(pos, Modifiers::NONE)
    }
    pub fn hover(&mut self, p: DVec3) {
        let e = self.at(p);
        self.pointer_moved(&e);
        self.settle();
    }
    pub fn click(&mut self, p: DVec3) {
        self.clicks(p, 1);
    }
    /// The last of `n` quick clicks.
    pub fn clicks(&mut self, p: DVec3, n: u32) {
        self.hover(p);
        let e = self.at(p);
        self.pointer_down(&e);
        self.settle();
        let e = self.at(p);
        self.pointer_up(e, n);
        self.settle();
    }
    fn settle(&mut self) {
        if self.stale {
            self.rebuild();
        }
    }
    pub fn world_volume(&self) -> f64 {
        self.doc.flat().iter().filter_map(|(m, xf)| Some(m.volume()? * xf.matrix3.determinant().abs())).sum()
    }
}

pub fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}
/// Size of the active model.
pub fn size(app: &App) -> DVec3 {
    app.doc.model.bounds().map_or(DVec3::ZERO, |(a, b)| b - a)
}
pub fn sized(app: &App, x: f64, y: f64, z: f64) {
    let s = size(app);
    assert!(s.distance(dvec3(x, y, z)) < 1e-6, "{s}");
}
/// A 2 × 2 × 2 box drawn with the tools.
pub fn cube() -> App {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("2;2", dvec3(1., 1., 0.));
    app.keys_typed("p");
    app.click(dvec3(0.9, 1.2, 0.));
    app.measure("2", dvec3(0.9, 1.2, 0.));
    near(app.world_volume(), 8.0);
    app
}

/// The box as a group: turned, unevenly scaled and mirrored.
pub fn skewed() -> App {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    let xf = DAffine3::from_scale_rotation_translation(
        dvec3(-0.5, 1.0, 1.5),
        DQuat::from_rotation_z(0.6) * DQuat::from_rotation_x(0.3),
        dvec3(3., 1., 0.5),
    );
    let all = HashSet::from([0]);
    assert!(app.edit_doc(|d| d.transform_insts(&all, &xf)));
    app.fit();
    app
}

#[test]
fn entering_a_group_does_not_move_the_view() {
    let mut app = skewed();
    let (cam, bounds) = (app.camera, app.bounds().unwrap());
    let xf = app.doc.insts[0].xf;
    let corner = dvec3(2., 2., 2.);
    let before = app.project(xf.transform_point3(corner)).unwrap();
    // Double click on its top face opens it.
    app.keys_typed(" ");
    let top = xf.transform_point3(dvec3(0.7, 1.2, 2.));
    app.click(top);
    assert_eq!(app.sole_inst(), Some(0));
    app.clicks(top, 2);
    assert_eq!(app.doc.depth(), 1);
    assert_eq!((app.camera.eye, app.camera.yaw, app.camera.pitch), (cam.eye, cam.yaw, cam.pitch));
    assert!(app.project(corner).unwrap().distance(before) < 1e-3);
    let now = app.bounds().unwrap();
    assert!(now.0.distance(bounds.0) + now.1.distance(bounds.1) < 1e-9);
    assert!(app.exit_group());
    assert!(app.project(xf.transform_point3(corner)).unwrap().distance(before) < 1e-3);
}

#[test]
fn tools_inside_a_skewed_group_use_world_lengths() {
    let mut app = skewed();
    near(app.world_volume(), 8.0 * 0.75);
    app.open_group(0);
    // Push/pull along the group's Z, which is stretched 1.5 times.
    app.keys_typed("p");
    app.click(dvec3(0.7, 1.2, 2.));
    assert!(app.tool().busy());
    app.measure("0.3", dvec3(0.7, 1.2, 2.));
    near(size(&app).z, 2.2);
    near(app.world_volume(), 8.8 * 0.75);
    // A 0.25 × 0.5 rectangle on the top, from its corner: twice as long locally along X.
    app.keys_typed("r");
    app.click(dvec3(0., 0., 2.2));
    app.measure("0.25;0.5", dvec3(1.2, 1.3, 2.2));
    let m = &app.doc.model;
    let (_, face) = m.faces().find(|(_, f)| (m.area(f) - 0.25).abs() < 1e-6).expect("a 0.5 × 0.5 local face");
    assert!(face.n.distance(DVec3::Z) < 1e-9);
    near(app.frame().area(face.n, m.area(face)), 0.125);
    app.keys_typed("p");
    app.click(dvec3(0.2, 0.25, 2.2));
    app.measure("-1.5", dvec3(0.2, 0.25, 2.2));
    near(app.world_volume(), (8.8 - 0.25) * 0.75);
    // A line locked to the group's Y axis.
    app.keys_typed("l");
    app.click(dvec3(1.0, 0., 2.2));
    let from = app.tool().snapping().anchor.unwrap();
    app.lock = Some(1);
    app.measure("0.75", dvec3(0.9, 1.3, 2.2));
    let end = from + DVec3::Y * 0.75;
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(end) < 1e-9));
    // The dangling line keeps the solid from having a volume.
    app.step(true);
    app.exit_group();
    near(app.world_volume(), (8.8 - 0.25) * 0.75);
}

#[test]
fn circles_are_round_in_the_world() {
    let mut app = skewed();
    app.open_group(0);
    app.keys_typed("c");
    app.click(dvec3(0.9, 1.1, 2.));
    app.measure("0.3", dvec3(1.2, 1.1, 2.));
    let (m, f) = (&app.doc.model, app.frame());
    let rim: HashSet<u32> = m.edges().filter(|(_, e)| e.curve).flat_map(|(_, e)| [e.a, e.b]).collect();
    assert_eq!(rim.len(), 24);
    let c = rim.iter().map(|&v| f.world(m.v(v))).sum::<DVec3>() / 24.0;
    for &v in &rim {
        near(f.world(m.v(v)).distance(c), 0.3);
        near(m.v(v).z, 2.0);
    }
}

#[test]
fn inference_works_across_the_group_boundary() {
    let mut app = skewed();
    // A loose line next to the group, then snapped to from inside.
    let end = dvec3(2., -0.5, 0.);
    app.edit(|m| m.draw(&[(dvec3(1., -0.5, 0.), end)], false));
    app.open_group(0);
    let f = app.frame();
    let e = app.at(f.local(end));
    assert_eq!(e.snap.kind, snap::Kind::End);
    assert!(f.world(e.snap.p).distance(end) < 1e-9);
    // The normal under the pointer is the local one, although the group is mirrored.
    let e = app.at(dvec3(0.7, 1.2, 2.));
    assert!(e.snap.n.unwrap().distance(DVec3::Z) < 1e-9);
    // Axis inference follows the group's own axes.
    app.keys_typed("l");
    let from = dvec3(0.7, 0.8, 2.);
    app.click(from);
    let from = app.tool().snapping().anchor.unwrap();
    for (i, axis) in snap::AXES.into_iter().enumerate() {
        let e = app.at(from + axis * 0.3);
        assert_eq!(e.snap.kind, snap::Kind::Axis(i));
        assert!((e.snap.p - from).cross(axis).length() < 1e-9);
    }
}

#[test]
fn moving_copying_and_placing_inside() {
    let mut app = skewed();
    app.open_group(0);
    // Turn the contents into a component within the group and copy it 1 m along the group's X.
    app.select_all();
    app.make_group(true);
    app.keys_typed("m");
    let corner = dvec3(0., 0., 2.);
    app.click(corner);
    assert!(app.tool().busy());
    app.with_tool(|t, app| t.ctrl(app));
    app.lock = Some(0);
    app.hover(corner - DVec3::X * 0.8);
    app.measure("1", corner);
    assert_eq!(app.doc.insts.len(), 2);
    let by = app.doc.insts[1].xf.translation - app.doc.insts[0].xf.translation;
    assert!(by.distance(dvec3(-2., 0., 0.)) < 1e-9, "{by}");
    near(app.world_volume(), 12.0);
    app.step(true);
    near(app.world_volume(), 6.0);
    assert_eq!(app.doc.depth(), 1);
    let def = app.doc.insts[0].def;
    app.place(def);
    app.click(dvec3(-1., -1., 0.));
    assert_eq!(app.doc.insts.len(), 2);
    assert!(app.tool_is(&tools::move_tool::INFO) && !app.tool().busy());
}

#[test]
fn cancelling_restores_the_document() {
    let mut app = skewed();
    app.open_group(0);
    let (n, before) = (app.undo.len(), app.doc.model.bounds());
    for (key, second) in [("p", dvec3(0.7, 1.2, 3.)), ("m", dvec3(1.5, 1.8, 2.))] {
        app.keys_typed(key);
        app.click(dvec3(0.7, 1.2, 2.));
        app.hover(second);
        assert_ne!(size(&app), DVec3::splat(2.), "{key}: no live preview");
        app.cancel();
        near(app.world_volume(), 6.0);
        assert_eq!(app.doc.model.bounds(), before);
    }
    assert_eq!(app.undo.len(), n);
}

#[test]
fn every_tool_survives_blind_use() {
    let mut app = skewed();
    app.open_group(0);
    let spots = [dvec3(0.7, 1.2, 2.), dvec3(2., 2., 2.), dvec3(1., 0., 2.), dvec3(-1., -1., 0.), dvec3(0., 0.4, 2.)];
    for t in TOOLS.iter().copied().flatten() {
        app.set_tool(t);
        for (i, p) in spots.into_iter().enumerate() {
            app.click(p);
            app.with_tool(|t, app| t.ctrl(app));
            app.hover(p + dvec3(0.1, 0.2, 0.));
            app.lock = [None, Some(0), Some(2)][i % 3];
            app.measure(["1", "0.5;0.5", "7s"][i % 3], p);
            app.measure("/3", p);
            assert!(!app.tool().hint().0.is_empty() && !app.tool().hint().1.is_empty());
        }
        app.step(true);
        app.step(false);
        app.cancel();
        assert!(!app.tool().busy());
        while app.exit_group() {}
        assert!(Doc::from_json(&app.doc.to_json().unwrap()).is_ok());
        if !app.doc.insts.is_empty() {
            app.open_group(0);
        }
    }
}

// ---- retyping the last value --------------------------------------------------------

/// Undo goes straight to before the operation, and redo to its latest form.
fn one_step(app: &mut App, steps: usize, before: DVec3) {
    assert_eq!(app.undo.len(), steps);
    let after = size(app);
    app.step(true);
    assert!(size(app).abs_diff_eq(before, 1e-9), "{} is not {before}", size(app));
    app.step(false);
    assert_eq!(size(app), after);
}

#[test]
fn retype_rectangle_and_circle() {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.click(dvec3(1.5, -1., 0.));
    let over = dvec3(0.3, 2., 0.);
    app.hover(over);
    for (text, y) in [("3;4", 4.0), ("2;1", 1.0), ("50cm;1.5", 1.5)] {
        app.measure(text, over);
        near(size(&app).y, y);
        // The side towards which it was drawn is kept, wherever the pointer is now.
        assert!(app.doc.model.bounds().unwrap().1.y < 1e-9);
    }
    app.measure("3;x", over);
    assert!(!app.note.is_empty());
    sized(&app, 0.5, 1.5, 0.);
    app.measure("1;1", over);
    sized(&app, 1., 1., 0.);
    one_step(&mut app, 1, DVec3::ZERO);

    let mut app = App::headless();
    app.keys_typed("c");
    app.click(DVec3::ZERO);
    app.click(dvec3(1., 0., 0.));
    app.measure("2", over);
    near(size(&app).x, 4.0);
    app.measure("6s", over);
    assert_eq!(app.doc.model.edges().count(), 6);
    app.measure("1", over);
    near(size(&app).x, 2.0);
    assert_eq!(app.doc.model.edges().count(), 6);
    one_step(&mut app, 1, DVec3::ZERO);
}

#[test]
fn retype_push_pull() {
    let mut app = cube();
    let (top, over) = (dvec3(0.9, 1.2, 2.), dvec3(1.2, 0.3, 2.));
    app.click(top);
    app.hover(top + DVec3::Z * 0.5);
    app.click(top + DVec3::Z * 0.5);
    let n = app.undo.len();
    for (text, z) in [("1", 3.0), ("3", 5.0), ("0.25", 2.25)] {
        app.measure(text, over);
        sized(&app, 2., 2., z);
        near(app.world_volume(), 4.0 * z);
    }
    // Nothing would be left of the operation: refused, and still retypable.
    app.measure("0", over);
    sized(&app, 2., 2., 2.25);
    app.measure("2", over);
    one_step(&mut app, n, DVec3::splat(2.));

    // Repeating by double click can be corrected as well, and carving stays carving.
    let mut app = cube();
    app.click(top);
    app.measure("-0.5", top);
    app.measure("1", over);
    sized(&app, 2., 2., 1.);
    let low = dvec3(0.9, 1.2, 1.);
    app.click(low);
    app.clicks(low, 2);
    app.measure("0.25", over);
    sized(&app, 2., 2., 0.75);
}

#[test]
fn retype_line() {
    let mut app = App::headless();
    app.keys_typed("l");
    app.click(DVec3::ZERO);
    app.click(dvec3(1., 0., 0.));
    let end = dvec3(1., 0., 0.);
    // The chain goes on, but the pointer has not left the end: this is about the first segment.
    app.measure("2", end);
    sized(&app, 2., 0., 0.);
    app.measure("3", dvec3(2., 0., 0.));
    sized(&app, 3., 0., 0.);
    assert_eq!(app.tool().snapping().anchor, Some(dvec3(3., 0., 0.)));
    // Away from it, about the next one.
    app.lock = Some(1);
    app.measure("1.5", dvec3(3., 1., 0.));
    sized(&app, 3., 1.5, 0.);
    app.measure("1", dvec3(3., 1.5, 0.));
    sized(&app, 3., 1., 0.);
    assert_eq!(app.undo.len(), 2);
    // Closing the triangle ends the chain; a shorter last side opens it again.
    app.click(DVec3::ZERO);
    assert!(!app.tool().busy());
    assert_eq!(app.doc.model.faces().count(), 1);
    app.measure("1", dvec3(1., 1., 0.));
    assert_eq!((app.doc.model.faces().count(), app.undo.len()), (0, 3));
    assert!(app.tool().busy());
}

#[test]
fn retype_move_and_copy() {
    let mut app = skewed();
    app.open_group(0);
    app.select_all();
    app.make_group(false);
    let n = app.undo.len();
    for copy in [false, true] {
        app.keys_typed("m");
        let corner = dvec3(0., 0., 2.);
        app.click(corner);
        if copy {
            app.with_tool(|t, app| t.ctrl(app));
        }
        app.lock = Some(0);
        app.hover(corner - DVec3::X * 0.8);
        app.click(corner - DVec3::X * 0.8);
        // The group's X is squeezed to one half.
        for (text, x) in [("1", -2.0), ("0.25", -0.5), ("-0.5", 1.0)] {
            app.measure(text, dvec3(1., 1., 2.));
            assert_eq!(app.doc.insts.len(), 1 + copy as usize);
            let at = app.doc.insts[copy as usize].xf.translation;
            assert!(at.distance(dvec3(x, 0., 0.)) < 1e-9, "{text}: {at}");
        }
        assert_eq!(app.undo.len(), n + 1);
        app.step(true);
        assert_eq!((app.doc.insts.len(), app.doc.insts[0].xf), (1, DAffine3::IDENTITY));
        app.set_tool(&tools::select::INFO);
        app.select_all();
    }
}

#[test]
fn retyping_ends_with_any_other_change() {
    let ways: [fn(&mut App); 6] = [
        |a| a.step(true),
        |a| a.keys_typed("p"),
        |a| a.edit(|m| m.draw(&[(DVec3::ZERO, dvec3(0., 0., 1.))], false)),
        |a| {
            a.select_all();
            a.delete();
        },
        |a| a.click(dvec3(-1., -1., 0.)),
        |a| a.cancel(),
    ];
    for (i, way) in ways.into_iter().enumerate() {
        let mut app = App::headless();
        app.click(DVec3::ZERO);
        app.measure("1;1", dvec3(1., 1., 0.));
        assert!(app.retypable);
        way(&mut app);
        assert!(!app.retypable, "{i}");
        let (before, n) = (size(&app), app.undo.len());
        assert!(!app.retype("2;2"));
        assert_eq!((size(&app), app.undo.len()), (before, n));
    }
}

#[test]
fn measurement_characters() {
    let mut app = App::headless();
    app.keys_typed("1/2:3'4\"[5]<6>-7r x");
    assert_eq!(app.typed, "1/2:3'4\"[5]<6>-7rx");
    app.cancel();
    // At the start they are not a measurement, except for dividing what was just made.
    app.keys_typed("/'<");
    assert_eq!(app.typed, "");
    app.click(DVec3::ZERO);
    app.measure("1;1", dvec3(1., 1., 0.));
    app.keys_typed("/3");
    assert_eq!(app.typed, "/3");
}

/// `cargo test --release -- --ignored --nocapture speed`
#[test]
#[ignore = "benchmark"]
fn speed() {
    let time = |name: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{name:<28} {:>9.3} ms", t.elapsed().as_secs_f64() * 1e3);
    };
    // A 60 x 60 field of separate boxes: 3600 solids, 21600 faces, 43200 edges.
    let mut verts = String::new();
    let (mut edges, mut faces, mut n) = (vec![], vec![], 0);
    for i in 0..3600 {
        let (x, y) = ((i % 60) as f64 * 2.0, (i / 60) as f64 * 2.0);
        for z in [0.0, 1.0] {
            for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                verts += &format!("{}[{},{},{z}]", if verts.is_empty() { "" } else { "," }, x + a, y + b);
            }
        }
        for k in 0..4 {
            let j = (k + 1) % 4;
            for (a, b) in [(k, j), (k + 4, j + 4), (k, k + 4)] {
                edges.push(format!("{{\"a\":{},\"b\":{}}}", n + a, n + b));
            }
            let nrm = ["0,-1,0", "1,0,0", "0,1,0", "-1,0,0"][k];
            faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[{nrm}]}}", n + k, n + j, n + j + 4, n + k + 4));
        }
        faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[0,0,1]}}", n + 4, n + 5, n + 6, n + 7));
        faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[0,0,-1]}}", n + 3, n + 2, n + 1, n));
        n += 8;
    }
    let json = format!("{{\"verts\":[{verts}],\"edges\":[{}],\"faces\":[{}]}}", edges.join(","), faces.join(","));
    let mut m = Model::default();
    time("load", &mut || m = Model::from_json(&json).unwrap());
    let mut scene = Scene::default();
    let build = |outlines| {
        let mut s = Scene::new(1);
        s.outlines = outlines;
        s.add(&m, &DAffine3::IDENTITY, None, &HashSet::new());
        s
    };
    time("build scene", &mut || scene = build(true));
    time("build without profiles", &mut || drop(build(false)));
    time("sort for x-ray", &mut || drop(crate::gl::far_to_near(&scene.tris, glam::Vec4::new(-20., -20., 30., 1.))));
    let ray = Ray { o: DVec3::new(60.5, 60.5, 50.0), d: -DVec3::Z };
    let mut hit = None;
    time("pick", &mut || hit = scene.raycast(&ray, |_| false));
    let mut app = App::headless();
    app.restore(Doc::from_model(m.clone()));
    app.fit();
    time("pointer inference", &mut || _ = std::hint::black_box(app.pointer(app.rect.center(), Modifiers::NONE)));
    // Slowest of many places, first plainly, then drawing a line with references, then for selecting.
    let slowest = |name: &str, app: &mut App, f: &dyn Fn(&mut App, Pos2)| {
        let worst = (0..200).map(|i| {
            let pos = app.rect.min + app.rect.size() * vec2((i * 37 % 200) as f32 / 200.0, i as f32 / 200.0);
            let t = std::time::Instant::now();
            f(app, pos);
            t.elapsed()
        });
        println!("{name:<28} {:>9.3} ms", worst.max().unwrap().as_secs_f64() * 1e3);
    };
    app.set_tool(&tools::rect::INFO);
    slowest("slowest hover", &mut app, &|a, p| _ = std::hint::black_box(a.pointer(p, Modifiers::NONE)));
    app.keys_typed("l");
    for i in 0..3 {
        let e = app.pointer(app.rect.center() + vec2(i as f32 * 90.0, 40.0), Modifiers::NONE);
        app.notice_click(&e);
    }
    let e = app.pointer(app.rect.center(), Modifiers::NONE);
    app.pointer_down(&e);
    slowest("slowest while drawing", &mut app, &|a, p| {
        let e = a.pointer(p, Modifiers::NONE);
        a.notice(&e, 0.0);
    });
    app.lock_axis(2);
    slowest("slowest while locked", &mut app, &|a, p| _ = std::hint::black_box(a.pointer(p, Modifiers::NONE)));
    app.cancel();
    slowest("slowest pick", &mut app, &|a, p| _ = std::hint::black_box(a.unit_at(p)));
    app.rebuild();
    let frame = |app: &mut App| {
        app.camera.orbit(DVec3::ZERO, 0.01, 0.0);
        app.steady();
        std::hint::black_box(app.gl_view(1.0));
    };
    time("1000 orbit frames", &mut || (0..1000).for_each(|_| frame(&mut app)));
    app.look.shadows.on = true;
    time("1000 with shadows on", &mut || (0..1000).for_each(|_| frame(&mut app)));
    app.look = Default::default();
    app.set_projection(crate::camera::Projection::Parallel);
    time("parallel inference", &mut || _ = std::hint::black_box(app.pointer(app.rect.center(), Modifiers::NONE)));
    time("undo snapshot", &mut || drop(std::hint::black_box(m.clone())));
    let half = m.verts().filter(|v| v.1.x > 60.5).map(|v| v.0).collect();
    time("move half", &mut || m.clone().translate(&half, DVec3::Z * 0.5));
    time("push/pull", &mut || { m.push_pull(match hit.unwrap().item { Item::Face(f) => f, _ => unreachable!() }, 1.0); });
    assert!((m.volume().unwrap() - 3601.0).abs() < 1e-6);
    time("draw a line", &mut || m.draw(&[(DVec3::new(60.0, 60.0, 2.0), DVec3::new(61.0, 61.0, 2.0))], false));
}

#[test]
fn line_centimetres_and_explicit_last_edit() {
    use crate::units::Unit;
    let mut app = App::headless();
    app.unit = Settings::default().unit;
    assert_eq!(app.unit.base(), Unit::Cm);
    app.keys_typed("l");
    app.click(DVec3::ZERO);
    app.measure("120", DVec3::X);
    sized(&app, 1.2, 0., 0.);
    app.with_tool(|t, _| t.edit_last_line());
    app.measure("85,5 cm", DVec3::Y);
    sized(&app, 0.855, 0., 0.);
    assert_eq!(app.undo.len(), 1);
    app.measure("250mm", dvec3(0.855, 1., 0.));
    sized(&app, 0.855, 0.25, 0.);
    app.step(true);
    sized(&app, 0.855, 0., 0.);
}

#[test]
fn line_edit_cancel_and_invalid_input_preserve_geometry() {
    let mut app = App::headless();
    app.keys_typed("l");
    app.click(DVec3::ZERO);
    app.click(DVec3::X);
    app.with_tool(|t, _| t.edit_last_line());
    app.measure("0cm", DVec3::Y);
    sized(&app, 1., 0., 0.);
    app.keys_typed("40cm");
    app.escape();
    sized(&app, 1., 0., 0.);
    assert!(!app.tool().busy());
}
