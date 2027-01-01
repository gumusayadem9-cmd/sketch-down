//! Benchmarks with the field of 3600 boxes that `tests::speed` uses, and others that real work runs into:
//! `cargo test --release -- --ignored --nocapture --test-threads 1 speed`

use super::*;
use crate::doc::SolidOp;
use crate::geom::Plane;
use crate::material::{Material, Materials, Paint, Picture, Texture};
use crate::model::Model;
use crate::note::{Anchor, Note, What};
use crate::render::Item;
use eframe::egui::Modifiers;
use glam::{DAffine3, DMat3, DQuat, DVec3, dvec3};
use std::hint::black_box;
use std::time::Instant;
use tools::{push_pull, rotate};

fn time<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    println!("{name:<32} {:>9.3} ms", t.elapsed().as_secs_f64() * 1e3);
    r
}
/// Repeats something that takes one frame; says what a usual one and a slow one cost.
fn frames(name: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut all: Vec<f64> = (0..n)
        .map(|i| {
            let t = Instant::now();
            f(i);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    all.sort_by(f64::total_cmp);
    println!("{name:<32} {:>9.3} ms", all[n / 2]);
    println!("{:<32} {:>9.3} ms", format!("{name}, slow"), all[n * 9 / 10]);
}

/// Separate unit boxes, two metres apart: 6 faces, 12 edges and 8 corners each.
pub fn field(side: usize) -> Model {
    let (mut verts, mut edges, mut faces, mut n) = (vec![], vec![], vec![], 0);
    for i in 0..side * side {
        let (x, y) = ((i % side) as f64 * 2.0, (i / side) as f64 * 2.0);
        for z in [0.0, 1.0] {
            for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                verts.push(format!("[{},{},{z}]", x + a, y + b));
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
    Model::from_json(&format!("{{\"verts\":[{}],\"edges\":[{}],\"faces\":[{}]}}", verts.join(","), edges.join(","), faces.join(","))).unwrap()
}
fn showing(m: Model) -> App {
    let mut app = App::headless();
    app.restore(Doc::from_model(m));
    app.fit();
    app.rebuild();
    app
}
/// The same for dragging, without the steps that snapped to where things are already.
fn drag(name: &str, n: usize, app: &mut App, to: impl Fn(usize) -> DVec3) {
    let mut all: Vec<f64> = vec![];
    for i in 0..n {
        let t = Instant::now();
        if step(app, to(i)) {
            all.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    all.sort_by(f64::total_cmp);
    assert!(all.len() > n / 4, "{name}: only {} steps", all.len());
    println!("{name:<32} {:>9.3} ms", all[all.len() / 2]);
    println!("{:<32} {:>9.3} ms", format!("{name}, slow"), all[all.len() * 9 / 10]);
}
/// What one movement of the mouse costs: finding what is there, the tool, and a new picture.
fn step(app: &mut App, to: DVec3) -> bool {
    let pos = at(app, to);
    let e = app.pointer(pos, Modifiers::NONE);
    app.pointer_moved(&e);
    let moved = app.stale;
    if moved {
        app.rebuild();
    }
    black_box(app.gl_view(1.0));
    moved
}
/// The top of the last box, with nothing behind it to snap to, and the view near it.
const TOP: DVec3 = dvec3(118.5, 118.5, 1.0);
fn closer(app: &mut App) {
    app.camera.fit(TOP - 4.0, TOP + 4.0, 1.25);
    app.steady();
}
fn at(app: &App, p: DVec3) -> Pos2 {
    app.camera.project(p, app.rect).unwrap()
}
fn half(app: &mut App) {
    let m = &app.doc.model;
    let right = |v: u32| m.v(v).x > 60.5;
    let edges = m.edges().filter(|e| right(e.1.a)).map(|e| Item::Edge(e.0));
    app.sel = edges.chain(m.faces().filter(|f| right(f.1.loops[0][0])).map(|f| Item::Face(f.0))).collect();
    app.rebuild();
}

#[test]
#[ignore = "benchmark"]
fn speed_drags() {
    let m = field(60);

    let mut app = showing(m.clone());
    closer(&mut app);
    app.set_tool(&push_pull::INFO);
    let from = at(&app, TOP);
    let e = app.pointer(from, Modifiers::NONE);
    time("take hold of a face", || app.pointer_down(&e));
    assert!(app.tool().busy());
    drag("drag push/pull", 40, &mut app, |i| TOP + DVec3::Z * (0.33 + i as f64 * 0.11));
    let e = app.pointer(from - vec2(0.0, 100.0), Modifiers::NONE);
    time("let go", || {
        app.pointer_down(&e);
        app.rebuild();
    });
    assert!(app.doc.model.volume().unwrap() > 3601.0);

    let mut app = showing(m.clone());
    closer(&mut app);
    app.sel = app.connected(&HashSet::from([app.item_at(from).unwrap()]));
    app.rebuild();
    app.keys_typed("m");
    let corner = TOP - dvec3(0.5, 0.5, 0.0);
    let e = app.at(corner);
    app.pointer_down(&e);
    assert!(app.tool().busy());
    drag("drag move, one box", 40, &mut app, |i| corner + DVec3::Z * (0.33 + i as f64 * 0.11));

    let mut app = showing(m.clone());
    half(&mut app);
    let mut grab = time("take hold of half", || grab::Grab::of(&app, app.sel.clone()).unwrap());
    let c = app.rect.center();
    frames("drag move, half", 20, |i| {
        black_box(app.pointer(c + vec2(i as f32 * 7.0, 0.0), Modifiers::NONE));
        grab.set(&mut app, DAffine3::from_translation(DVec3::Z * (0.1 + i as f64 * 0.1)));
        app.rebuild();
        black_box(app.gl_view(1.0));
    });
    time("drag move, half: let go", || {
        grab.finish(&mut app);
        app.rebuild();
    });
    assert_eq!(app.undo.len(), 1);

    let mut app = showing(m.clone());
    half(&mut app);
    app.set_tool(&rotate::INFO);
    app.lock_axis(2);
    app.click(dvec3(62.0, 62.0, 0.0));
    app.click(dvec3(80.0, 62.0, 0.0));
    assert!(app.tool().busy());
    drag("drag rotate, half", 40, &mut app, |i| dvec3(80.0, 63.0 + i as f64 * 1.3, 0.0));

    let mut app = showing(m.clone());
    frames("turn the view", 40, |_| {
        app.camera.orbit(DVec3::ZERO, 0.01, 0.0);
        app.steady();
        black_box(app.gl_view(1.0));
    });
    frames("select another face", 20, |i| {
        app.sel = HashSet::from([Item::Face(i as u32 * 17)]);
        app.stale = true;
        app.rebuild();
    });
    let ground = |x: f64| [dvec3(x, -3.0, 0.0), dvec3(x + 1.0, -3.0, 0.0), dvec3(x + 1.0, -2.0, 0.0), dvec3(x, -2.0, 0.0)];
    frames("draw a square in their plane", 10, |i| {
        let q = ground(i as f64 * 3.0);
        app.edit(|m| m.draw(&(0..4).map(|k| (q[k], q[(k + 1) % 4])).collect::<Vec<_>>(), false));
        app.rebuild();
    });
    assert_eq!(app.doc.model.faces().count(), 21610);
    frames("undo", 10, |_| app.step(true));
}

#[test]
#[ignore = "benchmark"]
fn speed_sections_and_notes() {
    let mut app = showing(field(60));
    let i = app.doc.add_section(dvec3(60.0, 60.3, 0.5), DVec3::Y, "K");
    app.doc.sections.active = Some(i);
    app.touch();
    app.rebuild();
    frames("drag an active section", 20, |k| {
        app.doc.sections.list[i].p.y = 30.3 + k as f64;
        (app.stale, app.stale_rest) = (true, true);
        app.rebuild();
        black_box(app.gl_view(1.0));
    });

    // Dimensions at three corners, one of which is being placed while half the model moves.
    let mut app = showing(field(60));
    for (a, b) in [((60., 60.), (61., 60.)), ((20., 20.), (21., 20.)), ((90., 20.), (91., 20.))] {
        let ends = [a, b].map(|(x, y)| Anchor::free(dvec3(x, y, 1.0)));
        app.doc.add_note(Note { what: What::Linear { ends, off: DVec3::Z, along: None, text: String::new() }, hidden: 0, tag: 0 });
    }
    app.touch();
    app.sel = HashSet::from([Item::Note(0)]);
    app.rebuild();
    let mut grab = grab::Grab::of(&app, app.sel.clone()).unwrap();
    frames("drag a dimension", 20, |k| {
        grab.set(&mut app, DAffine3::from_translation(DVec3::Z * (0.1 + k as f64 * 0.1)));
        app.rebuild();
        black_box(app.gl_view(1.0));
    });
    grab.abandon(&mut app);
}

#[test]
#[ignore = "benchmark"]
fn speed_instances() {
    let m = field(1);
    let all: HashSet<u32> = m.faces().map(|f| f.0).collect();
    let mut doc = Doc::from_model(m);
    doc.make_group(&all, &HashSet::new(), &HashSet::new(), true, "Kutu").unwrap();
    for i in 1..10_000 {
        let to = DAffine3::from_translation(dvec3((i % 100) as f64 * 2.0, (i / 100) as f64 * 2.0, 0.0));
        doc.copy_insts(&HashSet::from([0]), &to);
    }
    let mut app = App::headless();
    app.restore(doc);
    time("10,000 instances: show", || app.rebuild());
    app.fit();
    let c = app.rect.center();
    frames("10,000 instances: point", 20, |i| _ = black_box(app.pointer(c + vec2(i as f32 * 7.0, 0.0), Modifiers::NONE)));
    app.sel = HashSet::from([Item::Inst(5050)]);
    app.rebuild();
    let mut grab = grab::Grab::of(&app, app.sel.clone()).unwrap();
    frames("10,000 instances: drag one", 20, |k| {
        grab.set(&mut app, DAffine3::from_translation(DVec3::Z * (0.1 + k as f64 * 0.1)));
        app.rebuild();
        black_box(app.gl_view(1.0));
    });
    time("10,000 instances: let go", || {
        grab.finish(&mut app);
        app.rebuild();
    });
    app.doc.enter(77);
    app.reframe();
    frames("10,000 instances: edit one", 10, |_| {
        let f = app.doc.model.faces().next().unwrap().0;
        app.edit(|m| _ = m.push_pull(f, 0.01).unwrap());
        app.rebuild();
    });
    let text = app.doc.to_json().unwrap();
    time("10,000 instances: load", || black_box(Doc::from_json(&text).unwrap()));
}

/// A ball of `n` by `2n` faces.
fn ball(n: usize, r: f64) -> Model {
    let p = |i: usize, j: usize| {
        let (a, b) = (i as f64 / n as f64 * std::f64::consts::PI, j as f64 / n as f64 * std::f64::consts::PI);
        dvec3(a.sin() * b.cos(), a.sin() * b.sin(), a.cos()) * r
    };
    let (mut verts, mut edges, mut faces) = (vec![DVec3::Z * r], vec![], vec![]);
    let id = |i: usize, j: usize| if i == 0 { 0 } else if i == n { (2 * n * (n - 1) + 1) as u32 } else { (1 + (i - 1) * 2 * n + j % (2 * n)) as u32 };
    for i in 1..n {
        verts.extend((0..2 * n).map(|j| p(i, j)));
    }
    verts.push(DVec3::NEG_Z * r);
    for i in 0..n {
        for j in 0..2 * n {
            let mut l = vec![id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)];
            l.dedup();
            if l[0] == l[l.len() - 1] {
                l.pop();
            }
            let at: Vec<DVec3> = l.iter().map(|&v| verts[v as usize]).collect();
            for k in 0..l.len() {
                edges.push(crate::model::NewEdge { ends: [l[k], l[(k + 1) % l.len()]], soft: true, curve: 0 });
            }
            faces.push(crate::model::NewFace { loops: vec![l], n: crate::geom::newell(&at).normalize(), color: Default::default() });
        }
    }
    Model::assemble(verts, edges, faces).unwrap()
}

#[test]
#[ignore = "benchmark"]
fn speed_solids() {
    // Two balls of 2048 faces each.
    let mut doc = Doc::default();
    for (k, turn) in [0.0, 0.3].into_iter().enumerate() {
        let b = ball(32, 1.0);
        doc.model = b;
        let all: HashSet<u32> = doc.model.faces().map(|f| f.0).collect();
        let i = doc.make_group(&all, &HashSet::new(), &HashSet::new(), false, "Top").unwrap();
        doc.insts[i].xf = DAffine3::from_rotation_translation(DQuat::from_rotation_x(turn), dvec3(0.7, 0.2, 0.1) * k as f64) * doc.insts[i].xf;
    }
    for op in [SolidOp::Union, SolidOp::Subtract, SolidOp::Intersect] {
        let mut d = doc.clone();
        time(&format!("{op:?} of two balls"), || d.solid_op(op, &[0, 1], "K").unwrap());
    }
    let mut app = App::headless();
    app.restore(doc);
    time("show two smooth balls", || app.rebuild());
}

#[test]
#[ignore = "benchmark"]
fn speed_textures() {
    // Noise does not compress: some 2.5 MB each.
    let mut s = 1u32;
    let mut noise = |side: u32| {
        let px = (0..side * side).flat_map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            [(s >> 24) as u8, (s >> 16) as u8, (s >> 8) as u8, 255]
        });
        px.collect::<Vec<u8>>()
    };
    let mut all = Materials::default();
    for i in 0..3 {
        let p = Picture::from_pixels("n.png", 1000, 1000, noise(1000)).unwrap();
        let mut m = Material::new(format!("M{i}"), [200, 200, 200]);
        (m.id, m.texture) = (i + 1000, Some(Texture::new(Arc::new(p), 1.0)));
        all.add(Arc::new(m));
    }
    let mut glass = Material::new("Cam".into(), [120, 160, 200]);
    (glass.id, glass.alpha) = (2000, 90);
    all.add(Arc::new(glass));
    let mut m = field(40);
    for f in m.faces().map(|f| f.0).collect::<Vec<_>>() {
        m.paint(f, Some(Paint::of(if f % 2 == 0 { 2000 } else { 1000 + (f / 6 % 3) as u64 })));
    }
    let mut doc = Doc::from_model(m);
    doc.materials = Arc::new(all);
    let text = time("textured file: save", || doc.to_json().unwrap());
    println!("{} MB", text.len() / 1_000_000);
    let doc = time("textured file: load", || Doc::from_json(&text).unwrap());
    let mut app = App::headless();
    app.restore(doc);
    time("textured file: show", || app.rebuild());
    app.fit();
    app.look.shadows.on = true;
    let s = app.scene.clone();
    frames("turn: sort what is clear", 20, |i| _ = black_box(crate::gl::far_to_near(&s.clear, glam::Vec4::new(i as f32, -20., 30., 1.))));
    frames("turn: shadows on", 20, |_| {
        app.camera.orbit(DVec3::ZERO, 0.01, 0.0);
        app.steady();
        black_box(app.gl_view(1.0));
    });
}

#[test]
#[ignore = "benchmark"]
fn speed_scene() {
    use crate::render::Scene;
    let m = field(60);
    for outlines in [true, false] {
        frames(if outlines { "scene with profiles" } else { "scene without" }, 20, |_| {
            let mut s = Scene::new(1);
            s.outlines = outlines;
            s.add(&m, &DAffine3::IDENTITY, None, &HashSet::new());
            black_box(s);
        });
    }
}

/// How long the steps of a kernel operation take on the field.
#[test]
#[ignore = "benchmark"]
fn speed_kernel() {
    let m = field(60);
    let f = m.faces().find(|(_, f)| f.n.z > 0.5 && m.v(f.loops[0][0]).distance(dvec3(60., 60., 1.)) < 0.1).unwrap().0;
    let right: HashSet<u32> = m.verts().filter(|v| v.1.x > 60.5).map(|v| v.0).collect();
    let turn = DAffine3::from_mat3_translation(DMat3::from_rotation_z(0.1), dvec3(5., 0., 0.));
    frames("copy and drop a model", 20, |_| drop(black_box(m.clone())));
    frames("push/pull on a copy", 20, |i| _ = black_box(m.clone().push_pull(f, 0.5 + i as f64 * 0.1)));
    frames("drag half on a copy", 10, |_| _ = black_box(m.clone().drag(&right, &turn)));
    frames("move half on a copy", 10, |_| m.clone().translate(&right, DVec3::Z * 0.5));
    frames("turn half on a copy", 10, |_| m.clone().transform(&right, &turn));
    frames("volume", 10, |_| _ = black_box(m.volume()));
    frames("slice", 10, |_| _ = black_box(crate::section::slice(&m, &DAffine3::IDENTITY, &Plane::new(dvec3(0., 60.3, 0.), DVec3::Y))));
}
