//! Camera tools, projections and scenes, driven without a window.

use super::*;
use crate::camera::Projection;
use eframe::egui::{Modifiers, pos2};
use glam::dvec3;
use snap::Kind;
use tools::{Pointer, navigate, walk};

fn room() -> App {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("4;3", dvec3(1., 1., 0.));
    app.keys_typed("p");
    app.click(dvec3(1.5, 1.2, 0.));
    app.measure("2.5", dvec3(1.5, 1.2, 0.));
    app.keys_typed(" ");
    app.fit();
    app
}
fn drag(app: &mut App, from: Pos2, to: Pos2) {
    let e = app.pointer(from, Modifiers::NONE);
    app.pointer_down(&e);
    let e = app.pointer(to, Modifiers::NONE);
    app.pointer_moved(&e);
    app.pointer_up(e, 1);
}

#[test]
fn picking_and_inference_agree_with_every_projection() {
    let mut app = room();
    let (corner, middle, face) = (dvec3(4., 0., 2.5), dvec3(2., 0., 2.5), dvec3(2.3, 0., 1.1));
    let hidden = dvec3(4., 3., 0.);
    for p in [Projection::Parallel, Projection::TwoPoint, Projection::Perspective, Projection::Parallel] {
        app.set_projection(p);
        assert_eq!(app.camera.projection, p);
        for (at, kind) in [(corner, Kind::End), (middle, Kind::Mid), (face, Kind::Face)] {
            let e = app.at(at);
            assert_eq!(e.snap.kind, kind, "{p:?}");
            assert!(e.snap.p.distance(at) < 0.02, "{p:?} {} {at}", e.snap.p);
        }
        let e = app.at(hidden);
        assert_ne!(e.snap.kind, Kind::End, "{p:?}: a corner behind the box");
        assert!(matches!(app.item_at(app.project(face).unwrap()), Some(Item::Face(_))));
        // Through glass and wires it can be reached.
        app.look.style.xray = true;
        assert_eq!(app.at(hidden).snap.kind, Kind::End);
        app.look.style.xray = false;
        app.look.style.face = crate::look::FaceStyle::Wireframe;
        assert_eq!(app.at(hidden).snap.kind, Kind::End);
        assert!(app.surface_at(app.project(face).unwrap()).is_none());
        app.look.style.face = crate::look::FaceStyle::Textured;
    }
}

/// Zoomed far in and far out, parallel lines of sight still start in front of everything.
/// (Far out, the pointer snaps to whatever corner is within its few pixels of reach.)
#[test]
fn parallel_zoom_keeps_picking() {
    let mut app = room();
    app.set_projection(Projection::Parallel);
    let p = dvec3(2.3, 0., 1.1);
    for factor in [0.01, 1e4, 0.01] {
        app.camera.zoom(p, factor);
        app.steady();
        assert!(app.at(p).snap.p.distance(p) < 0.02 * app.camera.height, "{factor}");
        assert!(app.surface_at(app.project(p).unwrap()).is_some());
    }
}

#[test]
fn drawing_in_a_parallel_top_view() {
    let mut app = App::headless();
    app.set_projection(Projection::Parallel);
    app.view(std::f64::consts::FRAC_PI_2, -std::f64::consts::FRAC_PI_2);
    app.set_tool(&rect::INFO);
    app.click(dvec3(0.5, 0.5, 0.));
    app.measure("2;1", dvec3(1., 1., 0.));
    let (a, b) = app.doc.model.bounds().unwrap();
    assert!((b - a).distance(dvec3(2., 1., 0.)) < 1e-6);
    assert!(app.camera.parallel(), "views keep the projection");
}

#[test]
fn views_can_be_gone_back_through() {
    let mut app = room();
    let first = app.camera;
    app.view(0.0, 0.0);
    let second = app.camera;
    app.iso_view();
    let third = app.camera;
    assert!(first != second && second != third);
    app.go(true);
    assert_eq!(app.camera, second);
    app.go(true);
    assert_eq!(app.camera, first);
    assert!(!app.can_go(true));
    app.go(false);
    app.go(false);
    assert_eq!(app.camera, third);
    app.go(true);
    app.zoom_extents();
    assert!(!app.can_go(false), "moving on forgets the way forward");
}

#[test]
fn zoom_tools() {
    let mut app = room();
    app.keys_typed("z");
    assert!(app.tool_is(&navigate::ZOOM));
    app.measure("50mm", DVec3::ZERO);
    assert!((app.camera.fov - 39.6).abs() < 0.01);
    app.measure("20deg", DVec3::ZERO);
    assert_eq!(app.camera.fov, 20.0);
    app.measure("300", DVec3::ZERO);
    assert_eq!(app.camera.fov, 20.0);
    for p in [Projection::Perspective, Projection::Parallel] {
        app.set_projection(p);
        app.fit();
        app.set_tool(&navigate::ZOOM_WINDOW);
        // A box around the front face's right half.
        let (a, b) = (dvec3(3., 0., 0.4), dvec3(4., 0., 1.4));
        let [q, r] = [a, b].map(|p| app.project(p).unwrap());
        drag(&mut app, q, r);
        let [q, r] = [a, b].map(|p| app.project(p).unwrap());
        let (now, all) = (Rect::from_two_pos(q, r), app.rect);
        assert!(all.expand(80.0).contains_rect(now), "{now:?}");
        assert!(now.height() > all.height() * 0.6 || now.width() > all.width() * 0.6, "{now:?}");
    }
}

#[test]
fn zoom_selection_frames_faces_and_groups() {
    let mut app = room();
    app.select_all();
    app.make_group(false);
    app.zoom_selection();
    let whole = app.camera;
    app.fit();
    assert!(whole.eye.distance(app.camera.eye) < 1e-6);
    app.sel.clear();
    app.zoom_selection();
    assert_eq!(app.camera.eye, whole.eye);
}

#[test]
fn standing_and_walking() {
    let mut app = room();
    app.set_projection(Projection::Parallel);
    app.set_tool(&walk::POSITION);
    app.measure("1.7", DVec3::ZERO);
    // Stand on the roof, looking at a point on the ground to the south.
    let (q, r) = (app.project(dvec3(2., 1., 2.5)).unwrap(), app.project(dvec3(2., -2., 0.)).unwrap());
    drag(&mut app, q, r);
    let c = app.camera;
    assert!(c.eye.distance(dvec3(2., 1., 4.2)) < 0.02, "{}", c.eye);
    assert!((dvec3(2., -2., 0.) - c.eye).normalize().distance(c.forward()) < 0.02);
    assert!(app.tool_is(&navigate::LOOK) && c.projection == Projection::Perspective);
    app.measure("1", dvec3(2., -2., 0.));
    assert!((app.camera.eye.z - 3.5).abs() < 1e-9);

    // Walk off the roof: the eye ends up a metre above the ground.
    app.set_tool(&walk::WALK);
    let mid = app.rect.center();
    let e = app.pointer(mid, Modifiers::NONE);
    app.pointer_down(&e);
    let step = |app: &mut App, e: Pointer, n: usize| {
        for _ in 0..n {
            assert!(app.with_tool(|t, app| t.tick(app, &e, 0.05)));
        }
    };
    let up = Pointer { pos: mid - vec2(0.0, 106.0), ..e };
    step(&mut app, up, 40);
    let eye = app.camera.eye;
    assert!((eye.y - (1.0 - 1.6 * 2.0)).abs() < 0.05 && (eye.z - 1.0).abs() < 0.05, "{eye}");

    // Turn round: the wall stops us, unless we may pass through it.
    app.camera.yaw += std::f64::consts::PI;
    step(&mut app, up, 200);
    let y = app.camera.eye.y;
    assert!((-0.6..-0.3).contains(&y), "{y}");
    let ghost = Pointer { mods: Modifiers::ALT, ..up };
    step(&mut app, ghost, 20);
    assert!(app.camera.eye.y > 0.5);
    app.pointer_up(e, 1);
    assert!(!app.with_tool(|t, app| t.tick(app, &e, 0.05)));
}

#[test]
fn scenes() {
    let mut app = room();
    let first = app.camera;
    app.add_page();
    app.look.shadows.on = true;
    app.restyle(|s| s.xray = true);
    app.view(0.0, 0.0);
    app.add_page();
    assert_eq!(app.doc.pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Sahne 1", "Sahne 2"]);
    let look = app.look;

    app.turn_page(-1);
    assert_eq!((app.camera, app.look), (first, Look::default()));
    app.turn_page(-1);
    assert_eq!((app.tabs.current, app.look), (Some(1), look));
    app.turn_page(1);
    assert_eq!(app.tabs.current, Some(0));

    app.rename_page(0, "  Giriş ");
    app.rename_page(0, "   ");
    app.move_page(0, false);
    app.move_page(0, true);
    assert_eq!((app.doc.pages[1].name.as_str(), app.tabs.current), ("Giriş", Some(1)));
    app.iso_view();
    app.update_page(1);
    assert_eq!((app.doc.pages[1].name.as_str(), app.doc.pages[1].camera), ("Giriş", app.camera));

    // Every change is one undo step, and the geometry stays.
    let n = app.undo.len();
    app.delete_page(1);
    assert_eq!((app.doc.pages.len(), app.undo.len(), app.tabs.current), (1, n + 1, None));
    app.step(true);
    assert_eq!(app.doc.pages.len(), 2);
    app.tabs.current = Some(7);
    app.turn_page(1);
    assert_eq!(app.tabs.current, Some(0));

    // Play goes on from the current one.
    app.play(true);
    assert!(app.playing() && app.tabs.current == Some(1));
    app.play(false);
    assert!(!app.playing());
}

#[test]
fn the_style_travels_with_the_file_and_the_settings() {
    let dir = std::env::temp_dir().join(format!("sketch-down-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.skd");
    let mut app = room();
    app.path = Some(file.clone());
    app.set_projection(Projection::Parallel);
    app.restyle(|s| s.edges = false);
    app.look.fog.on = true;
    assert!(app.save(false));
    let (camera, look) = (app.camera, app.look);

    let mut other = App::headless();
    other.load(file);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(other.look, look);
    assert!(other.camera.eye.distance(camera.eye) < 1e-6 && other.camera.parallel());
    assert!(other.settings.style.edges, "opening a file does not change the user's own style");
    assert!(!app.settings.style.edges);
}

#[test]
fn going_back_to_the_file_can_be_undone() {
    let dir = std::env::temp_dir().join(format!("sketch-down-revert-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = room();
    app.path = Some(dir.join("a.skd"));
    assert!(app.save(false));
    let (edges, camera) = (app.doc.model.edges().count(), app.camera);
    app.edit(|m| m.draw(&[(dvec3(9., 9., 0.), dvec3(9., 9., 5.))], false));
    assert!(app.dirty);
    app.revert();
    assert_eq!((app.doc.model.edges().count(), app.dirty), (edges, false));
    assert!(app.camera.eye == camera.eye && app.path.is_some());
    app.step(true);
    assert_eq!((app.doc.model.edges().count(), app.dirty), (edges + 1, true));
    // A file that is gone changes nothing.
    std::fs::remove_dir_all(&dir).unwrap();
    app.revert();
    assert!(app.doc.model.edges().count() == edges + 1 && app.dirty && !app.note.is_empty());
}

#[test]
fn shift_letters_are_not_shortcuts() {
    use egui::{Event, Key, RawInput};
    let mut app = room();
    app.view(0.0, 0.0);
    app.camera.eye = dvec3(-50., 0., 0.);
    let far = app.camera;
    let ctx = egui::Context::default();
    let press = |mods, text: &str| RawInput {
        events: vec![
            Event::ModifiersChanged(mods),
            Event::Key { key: Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: mods },
            Event::Text(text.into()),
            // Let go within the same frame.
            Event::ModifiersChanged(Modifiers::NONE),
        ],
        ..Default::default()
    };
    let send = |app: &mut App, input| {
        let e = app.pointer(pos2(5.0, 5.0), Modifiers::NONE);
        ctx.run_ui(input, |ui| app.keys(ui.ctx(), &e)).textures_delta.clear();
    };
    send(&mut app, press(Modifiers::SHIFT, "Z"));
    assert!(!app.tool_is(&navigate::ZOOM) && app.camera != far, "zoom extents");
    send(&mut app, press(Modifiers::NONE, "z"));
    assert!(app.tool_is(&navigate::ZOOM));
}
