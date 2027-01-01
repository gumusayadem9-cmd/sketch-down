//! Faces painted differently in front and behind.

use super::{cube, near, skewed};
use crate::app::App;
use crate::doc::Doc;
use crate::material::{Paint, Paints, Uv};
use crate::render::{Scene, TRI_WORDS};
use eframe::egui::Modifiers;
use glam::{DAffine3, DVec3, dvec3};
use std::collections::HashSet;

const CTRL: Modifiers = Modifiers::COMMAND;
const RED: Option<Paint> = Some(Paint::Plain([200, 0, 0]));
const BLUE: Option<Paint> = Some(Paint::Plain([0, 0, 200]));

fn with(app: &App, n: DVec3) -> u32 {
    app.doc.model.faces().find(|(_, f)| f.n.dot(n) > 0.99).unwrap().0
}
fn paints(app: &App, n: DVec3) -> Paints {
    app.doc.model.face(with(app, n)).unwrap().color
}
/// An open box, looked into from above.
fn tray() -> App {
    let mut app = cube();
    let top = with(&app, DVec3::Z);
    app.edit(|m| m.erase_faces([top]));
    (app.camera.yaw, app.camera.pitch) = (1.2, -1.3);
    app.fit();
    app
}

#[test]
fn painting_hits_the_side_in_view() {
    let mut app = tray();
    app.color = RED;
    app.keys_typed("b");
    let floor = dvec3(1.1, 0.9, 0.0);
    app.click(floor);
    assert_eq!(paints(&app, -DVec3::Z), Paints { front: None, back: RED });
    app.camera.pitch = 0.6;
    app.fit();
    app.color = BLUE;
    app.click(floor);
    assert_eq!(paints(&app, -DVec3::Z), Paints { front: BLUE, back: RED });
    // Taking the colour up looks at the same side.
    app.color = None;
    app.click_with(floor, Modifiers::ALT);
    assert_eq!(app.color, BLUE);
    let kept = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    assert_eq!(kept.model.face(with(&app, -DVec3::Z)).unwrap().color, Paints { front: BLUE, back: RED });

    // Through all inner sides at once, and in a mirrored group.
    let mut app = tray();
    app.color = RED;
    app.keys_typed("b");
    app.click_with(floor, CTRL);
    assert!(app.doc.model.faces().all(|(_, f)| f.color == Paints { front: None, back: RED }));
    let mut app = skewed();
    app.doc.enter(0);
    app.touch_model();
    app.settle();
    for (i, f) in app.doc.model.faces() {
        let (c, n) = (app.doc.model.v(f.loops[0][0]), app.frame().normal(f.n));
        let seen = n.dot(app.camera.eye - app.frame().world(c)) > 0.0;
        assert_eq!(app.sees_back(i), !seen);
    }
    assert!(app.doc.model.faces().filter(|f| !app.sees_back(f.0)).count() <= 3);
}

#[test]
fn sides_stay_through_edits() {
    let both = Paints { front: RED, back: BLUE };
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("2;2", dvec3(1., 1., 0.));
    let f = app.doc.model.faces().next().unwrap().0;
    app.edit(|m| {
        m.paint_side(f, false, RED);
        m.paint_side(f, true, BLUE);
    });
    // Cut in two, both halves keep both sides.
    app.edit(|m| m.draw(&[(dvec3(1., 0., 0.), dvec3(1., 2., 0.))], false));
    assert_eq!(app.doc.model.faces().filter(|(_, f)| f.color == both).count(), 2);
    app.step(true);
    // Pushed up, the face left behind is turned to look outward, but seen from below it is what it was.
    app.edit(|m| _ = m.push_pull(f, 1.0));
    near(app.doc.model.volume().unwrap(), 4.0);
    assert_eq!((paints(&app, DVec3::Z), paints(&app, DVec3::X)), (both, both));
    assert_eq!(paints(&app, -DVec3::Z), both.turned());
    // The command gives the front the other place, as in SketchUp.
    let top = with(&app, DVec3::Z);
    app.sel = HashSet::from([super::Item::Face(top)]);
    app.reverse();
    assert_eq!(app.doc.model.face(top).unwrap().color, both);
    app.step(true);

    let d = &mut app.doc;
    let faces = d.model.faces().map(|f| f.0).collect();
    d.make_group(&faces, &HashSet::new(), &HashSet::new(), true, "G").unwrap();
    d.insts[0].xf = DAffine3::from_scale(dvec3(-1., 1., 2.));
    d.explode(&HashSet::from([0]));
    assert_eq!(d.model.faces().filter(|(_, f)| f.color == both).count(), 5);
    assert_eq!(paints(&app, -DVec3::Z), both.turned());
    assert_eq!(app.doc.paints().iter().map(|p| p.1).collect::<Vec<_>>(), [6, 6]);
}

#[test]
fn what_is_drawn_for_each_side() {
    let mut app = tray();
    let floor = with(&app, -DVec3::Z);
    let glass = app.doc.materials.iter().count();
    assert_eq!(glass, 0);
    let clear = crate::material::stock::all().iter().find(|m| m.see_through()).unwrap().id;
    app.doc.bring(Paint::of(clear));
    let clear = Some(Paint::of(clear));
    let drawn = |app: &App, p: Paints| {
        let mut m = app.doc.model.clone();
        m.paint_side(floor, false, p.front);
        m.paint_side(floor, true, p.back);
        let mut s = Scene::new(1);
        s.materials = app.doc.materials.clone();
        s.add(&m, &DAffine3::IDENTITY, None, &HashSet::new());
        let flags = |t: &[u32]| t.chunks(TRI_WORDS * 3).map(|t| f32::from_bits(t[7]) as u32 & 127).filter(|f| *f > 0).collect::<Vec<_>>();
        assert_eq!(s.pick.len(), 10);
        (flags(&s.tris), flags(&s.clear))
    };
    assert_eq!(drawn(&app, RED.into()), (vec![33, 33], vec![]));
    assert_eq!(drawn(&app, Paints { front: RED, back: None }), (vec![1, 1], vec![]));
    assert_eq!(drawn(&app, Paints { front: None, back: RED }), (vec![32, 32], vec![]));
    assert_eq!(drawn(&app, Paints { front: RED, back: BLUE }), (vec![65, 96, 65, 96], vec![]));
    assert_eq!(drawn(&app, Paints { front: clear, back: None }), (vec![], vec![33, 33]));
    assert_eq!(drawn(&app, Paints { front: clear, back: RED }), (vec![96, 96], vec![65, 65]));
}

#[test]
fn a_picture_reads_the_right_way_on_the_back() {
    let mut app = tray();
    app.choose_paint(Some(Paint::of(1)));
    let wall = with(&app, DVec3::X);
    let back = app.doc.model.face(wall).unwrap().n * -1.0;
    (app.camera.yaw, app.camera.pitch) = (0.2, -0.9);
    app.fit();
    assert!(app.sees_back(wall));
    app.click(dvec3(2.0, 1.1, 1.3));
    assert_eq!(app.doc.model.uv_of(wall, true), Some(Uv::aligned(back)));
    assert_eq!(app.doc.model.uv_of(wall, false), None);
    // Its place is changed on the side in view.
    app.sel = HashSet::from([super::Item::Face(wall)]);
    app.lay_picture(|uv, _| Uv { u: [0.0, 1.0, 0.0, 0.25], ..uv });
    assert_eq!(app.papered().unwrap().1.u, [0.0, 1.0, 0.0, 0.25]);
}
