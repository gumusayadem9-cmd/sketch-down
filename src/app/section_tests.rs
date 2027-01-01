//! Section planes, driven like the viewport does.

use super::*;
use crate::geom::Plane;
use crate::section::{SectionLook, hides};
use eframe::egui::vec2 as v2;
use glam::{DAffine3, dvec3};
use snap::{Kind, Snapping};
use tools::{move_tool, section, select};

/// A loose box 2 × 2 × 2 at the origin, and one as a group beside it.
fn boxes() -> App {
    let mut app = App::headless();
    for x in [4.0, 0.0] {
        let p = [(0., 0.), (2., 0.), (2., 2.), (0., 2.)].map(|(a, b)| dvec3(a + x, b, 0.));
        app.doc.model.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
        let (f, n) = app.doc.model.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        app.doc.model.push_pull(f, 2. * n).unwrap();
        if x > 0.0 {
            let faces = app.doc.model.faces().map(|f| f.0).collect();
            app.doc.make_group(&faces, &HashSet::new(), &HashSet::new(), false, "Grup").unwrap();
        }
    }
    app.touch();
    app.fit();
    app
}
fn screen(app: &App, p: DVec3) -> Pos2 {
    app.camera.project(p, app.rect).unwrap()
}
/// Places a plane on the top of the loose box and brings it down to `z`.
fn cut_at(z: f64) -> App {
    let mut app = boxes();
    app.set_tool(&section::INFO);
    app.click(dvec3(1., 1., 2.));
    app.naming = None;
    app.edit_doc(|d| d.sections.list[0].p.z = z);
    app.rebuild();
    app
}

#[test]
fn placing_on_a_face_and_naming() {
    let mut app = boxes();
    app.set_tool(&section::INFO);
    app.click(dvec3(1., 1., 2.));
    let s = &app.doc.sections.list[0];
    assert!((s.n - DVec3::Z).length() < 1e-9 && (s.p.z - 2.).abs() < 1e-9);
    assert_eq!((app.doc.sections.active, app.sole_section()), (Some(0), Some(0)));
    assert!(app.naming.is_some());
    app.naming = None;
    app.rename_section(0, " Zemin ", "A");
    assert_eq!((&app.doc.sections.list[0].name[..], &app.doc.sections.list[0].symbol[..]), ("Zemin", "A"));
    // An arrow chooses the direction, whatever is under the pointer.
    app.lock_axis(0);
    app.click(dvec3(1., 1., 2.));
    assert_eq!(app.doc.sections.list[1].n, DVec3::X);
    assert_eq!((app.doc.sections.active, app.lock), (Some(1), None));
    app.step(true);
    assert_eq!((app.doc.sections.list.len(), app.doc.sections.active), (1, Some(0)));
    app.step(true);
    assert!(app.doc.sections.is_empty());
}

#[test]
fn what_is_cut_off_is_neither_picked_nor_snapped_to() {
    let mut app = boxes();
    let top = dvec3(1.9, 0.5, 2.);
    let corners = [dvec3(2., 2., 2.), dvec3(4., 0., 2.), dvec3(2., 0., 2.)];
    let ctx = Snapping::default();
    assert!(matches!(app.item_at(screen(&app, top)), Some(Item::Face(_))));
    for c in corners {
        assert!(matches!(app.snap(screen(&app, c), &ctx).kind, Kind::End));
    }
    app = cut_at(0.5);
    let pl = Plane::new(DVec3::Z * 0.5, DVec3::Z);
    // Everywhere on the screen.
    for x in 0..40 {
        for y in 0..32 {
            let pos = pos(x as f32 * 25.0, y as f32 * 25.0);
            let s = app.snap(pos, &ctx);
            let origin = s.p.length() < 1e-9;
            assert!(s.kind == Kind::Free || origin || !hides(&pl, s.p), "{:?} at {}", s.kind, s.p);
        }
    }
    for c in corners {
        let s = app.snap(screen(&app, c), &ctx);
        assert!(!hides(&pl, s.p) || s.kind == Kind::Free, "{:?} at {}", s.kind, s.p);
    }
    // The middle of an upright edge, above the cut, is gone; that of a lower one is as it was.
    let s = app.snap(screen(&app, dvec3(2., 0., 0.25)), &ctx);
    assert_ne!(s.kind, Kind::Mid);
    let s = app.snap(screen(&app, dvec3(1., 0., 0.)), &ctx);
    assert!(s.kind == Kind::Mid && s.p.distance(dvec3(1., 0., 0.)) < 1e-9);
    app.look.sections.cuts = false;
    (app.stale, app.stale_rest) = (true, true);
    app.rebuild();
    assert!(matches!(app.item_at(screen(&app, top)), Some(Item::Face(_))));
}
fn pos(x: f32, y: f32) -> Pos2 {
    Pos2::ZERO + v2(x, y)
}

#[test]
fn a_plane_is_picked_by_its_border_and_switched_by_double_click() {
    let mut app = cut_at(0.5);
    app.set_tool(&select::INFO);
    app.select_none();
    app.rebuild();
    let c = app.scene.planes[0].corners;
    let border = c[0].lerp(c[1], 0.3);
    assert_eq!(app.item_at(screen(&app, border)), Some(Item::Section(0)));
    assert_ne!(app.item_at(screen(&app, (c[0] + c[2]) * 0.5)), Some(Item::Section(0)));
    app.clicks(border, 2);
    assert_eq!(app.doc.sections.active, None);
    assert!(app.scene.cut_by.is_empty() && app.rest.cut_by.is_empty());
    app.clicks(border, 2);
    assert_eq!(app.doc.sections.active, Some(0));
    assert_eq!((app.scene.cut_by.len(), app.rest.cut_by.len()), (1, 1));
    // Not shown, it cuts but cannot be picked.
    app.look.sections.planes = false;
    (app.stale, app.stale_rest) = (true, true);
    app.rebuild();
    assert_ne!(app.item_at(screen(&app, border)), Some(Item::Section(0)));
    assert_eq!(app.scene.cut_by.len(), 1);
}

#[test]
fn moving_turning_reversing_hiding_and_deleting() {
    let mut app = cut_at(1.5);
    app.set_tool(&move_tool::INFO);
    let c = app.scene.planes[0].corners;
    let border = c[0].lerp(c[1], 0.3);
    app.click(border);
    app.hover(border + dvec3(0.1, 0.1, -0.4));
    app.measure("0,5", border);
    let s = &app.doc.sections.list[0];
    assert!((s.p.z - 1.).abs() < 1e-9 || (s.p.z - 2.).abs() < 1e-9, "{}", s.p);
    assert!((s.n - DVec3::Z).length() < 1e-12);
    app.step(true);
    assert_eq!(app.doc.sections.list[0].p.z, 1.5);
    app.sel = HashSet::from([Item::Section(0)]);

    let mut g = grab::Grab::of(&app, app.sel.clone()).unwrap();
    g.set(&mut app, DAffine3::from_rotation_x(std::f64::consts::FRAC_PI_2));
    g.finish(&mut app);
    assert!((app.doc.sections.list[0].n + DVec3::Y).length() < 1e-9);
    app.reverse_section();
    assert!((app.doc.sections.list[0].n - DVec3::Y).length() < 1e-9);
    app.face_section();
    assert!((app.camera.forward() + DVec3::Y).length() < 1e-6, "{}", app.camera.forward());

    app.hide_selected();
    app.rebuild();
    assert!(app.scene.planes.is_empty() && app.scene.cut_by.len() == 1);
    app.unhide_group(false);
    app.rebuild();
    assert_eq!((app.scene.planes.len(), app.sole_section()), (1, Some(0)));
    app.delete();
    assert!(app.doc.sections.is_empty());
    app.step(true);
    assert_eq!(app.doc.sections.active, Some(0));
}

#[test]
fn scenes_remember_which_plane_cuts() {
    let mut app = cut_at(0.5);
    app.add_page();
    app.set_tool(&section::INFO);
    app.lock_axis(0);
    app.click(dvec3(1., 1., 0.5));
    app.naming = None;
    app.add_page();
    assert_eq!(app.doc.sections.active, Some(1));
    let steps = app.undo.len();
    app.go_page(0);
    assert_eq!(app.doc.sections.active, Some(0));
    app.look.sections = SectionLook { fill: false, ..app.look.sections };
    app.update_page(0);
    app.go_page(1);
    assert_eq!((app.doc.sections.active, app.look.sections.fill), (Some(1), true));
    app.go_page(0);
    assert!(!app.look.sections.fill);
    // Going to a scene is no step to undo, changing one is.
    assert_eq!(app.undo.len(), steps + 1);
    // A scene from an older file leaves the planes as they are.
    Arc::make_mut(&mut app.doc.pages)[1].cuts = None;
    app.go_page(1);
    assert_eq!(app.doc.sections.active, Some(0));
}

#[test]
fn a_band_around_what_is_left_selects_it() {
    let mut app = cut_at(0.5);
    app.select_none();
    app.rebuild();
    let all: Vec<Pos2> = (0..8)
        .map(|i| dvec3((i & 1) as f64 * 2., (i >> 1 & 1) as f64 * 2., (i >> 2 & 1) as f64 * 0.5))
        .map(|p| screen(&app, p))
        .collect();
    select::region_select(&mut app, &Rect::from_points(&all).expand(3.0), true, selection::Pick::Replace);
    let p = selection::Parts::of(&app.sel);
    // All of the box but its top and the edges around it.
    assert_eq!((p.faces.len(), p.edges.len(), p.insts.len()), (5, 8, 0));
}

#[test]
fn the_inside_of_a_cut_covers_what_is_behind() {
    let mut app = cut_at(1.0);
    app.set_tool(&select::INFO);
    let on = dvec3(0.7, 0.9, 1.);
    let e = app.at(on);
    assert_eq!((app.item_at(e.pos), app.face_at(e.pos)), (None, None), "not the floor of the box");
    let s = app.snap(e.pos, &Snapping::default());
    assert_eq!(s.kind, Kind::Face);
    assert!(s.p.distance(on) < 1e-6 && s.n.unwrap().cross(DVec3::Z).length() < 1e-9 && app.on_cut(s.p));
    // Its corners are there to be snapped to.
    let e = app.at(dvec3(2., 0., 1.));
    assert!(e.snap.kind.point() && e.snap.p.distance(dvec3(2., 0., 1.)) < 1e-9);
    // Of a closed group the fill stands for the group.
    let e = app.at(dvec3(5., 1., 1.));
    assert_eq!(app.item_at(e.pos), Some(Item::Inst(0)));
    // Without a fill one looks inside.
    app.look.sections.fill = false;
    app.rebuild();
    app.stale_rest = true;
    app.rebuild();
    let e = app.at(on);
    assert!(app.face_at(e.pos).is_some());
}

#[test]
fn planes_are_copied_and_pasted() {
    let mut app = cut_at(1.0);
    let ctx = egui::Context::default();
    app.sel = HashSet::from([Item::Section(0)]);
    (clipboard::COPY.run)(&mut app, &ctx);
    (clipboard::PASTE.run)(&mut app, &ctx);
    let steps = app.undo.len();
    let at = app.at(dvec3(3., 3., 0.)).snap.p;
    app.click(at);
    let s = &app.doc.sections;
    assert_eq!((s.list.len(), s.active, app.undo.len()), (2, Some(0), steps + 1));
    assert!(s.list[1].id != s.list[0].id && s.list[1].p.distance(at) < 1e-9 && s.list[1].n == s.list[0].n);
    assert_eq!(app.sel, HashSet::from([Item::Section(1)]));
    // In another document, along with geometry, exactly where it was.
    app.sel.extend([Item::Section(0), Item::Inst(0)]);
    (clipboard::COPY.run)(&mut app, &ctx);
    app.doc = Doc::default();
    app.touch();
    app.rebuild();
    (clipboard::PASTE_IN_PLACE.run)(&mut app, &ctx);
    let s = &app.doc.sections;
    assert_eq!((app.doc.insts.len(), s.list.len(), s.active), (1, 2, None));
    assert!((s.list[0].p.z - 1.0).abs() < 1e-9);
    assert_eq!(app.sel.len(), 3);
}
