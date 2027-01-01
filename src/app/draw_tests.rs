//! Drives the drawing and extruding tools without a window.

use super::tests::{near, size, sized, skewed};
use super::*;
use crate::model::Model;
use eframe::egui::Modifiers;
use glam::{DAffine3, dvec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use tools::{TOOLS, ToolInfo};

const SHIFT: Modifiers = Modifiers::SHIFT;

fn tool(name: &str) -> &'static ToolInfo {
    TOOLS.iter().copied().flatten().find(|t| t.en == name).expect("a tool of that name")
}
fn with(name: &str) -> App {
    let mut app = App::headless();
    app.set_tool(tool(name));
    app
}
fn counts(app: &App) -> (usize, usize) {
    (app.doc.model.edges().count(), app.doc.model.faces().count())
}
fn area(app: &App) -> f64 {
    app.doc.model.faces().map(|(_, f)| app.frame().area(f.n, app.doc.model.area(f))).sum()
}
fn curve(app: &App) -> Vec<DVec3> {
    let m = &app.doc.model;
    let mut on: Vec<u32> = m.edges().filter(|(_, e)| e.curve).flat_map(|(_, e)| [e.a, e.b]).collect();
    on.sort_unstable();
    on.dedup();
    on.into_iter().map(|v| app.frame().world(m.v(v))).collect()
}
/// All corners of the curve are `r` away from `c`, in the world.
fn round(app: &App, c: DVec3, r: f64) {
    for p in curve(app) {
        near(p.distance(c), r);
    }
}
fn move_with(app: &mut App, p: DVec3, mods: Modifiers) {
    let e = app.at(p);
    let e = app.pointer(e.pos, mods);
    app.pointer_moved(&e);
}
fn ctrl(app: &mut App) {
    app.with_tool(|t, app| t.ctrl(app));
}
fn alt(app: &mut App) {
    app.with_tool(|t, app| t.alt(app));
}
fn cube() -> App {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("2;2", dvec3(1., 1., 0.));
    app.keys_typed("p");
    app.click(dvec3(0.9, 1.2, 0.));
    app.measure("2", dvec3(0.9, 1.2, 0.));
    app
}

// ---- rectangles -----------------------------------------------------------------------

#[test]
fn square_and_golden_rectangles() {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.click(dvec3(1.5, 1.52, 0.));
    let s = size(&app);
    near(s.x, s.y);
    app.step(true);
    app.click(DVec3::ZERO);
    app.click(dvec3(1.62, 1.0, 0.));
    let s = size(&app);
    near(s.x / s.y, 1.618_033_988);
    app.step(true);
    // Shift holds the proportion far away from it.
    app.click(DVec3::ZERO);
    app.hover(dvec3(1.0, 1.01, 0.));
    let far = dvec3(2.5, 1.5, 0.);
    move_with(&mut app, far, SHIFT);
    let e = app.at(far);
    let e = app.pointer(e.pos, SHIFT);
    app.pointer_down(&e);
    let s = size(&app);
    near(s.x, s.y);
    near(s.x, 2.0);
}

#[test]
fn rectangles_from_the_centre_and_single_sides() {
    let mut app = App::headless();
    ctrl(&mut app);
    app.click(dvec3(1., 1., 0.));
    app.measure("2;1", dvec3(1.7, 1.2, 0.));
    let b = app.doc.model.bounds().unwrap();
    assert!(b.0.distance(dvec3(0., 0.5, 0.)) + b.1.distance(dvec3(2., 1.5, 0.)) < 0.01);
    let over = dvec3(2.5, 2.5, 0.);
    app.measure("3;", over);
    sized(&app, 3., 1., 0.);
    app.measure(";2", over);
    sized(&app, 3., 2., 0.);
    app.measure("-3;2", over);
    sized(&app, 3., 2., 0.);
    let now = app.doc.model.bounds().unwrap();
    assert!(((now.0 + now.1) / 2.).distance((b.0 + b.1) / 2.) < 1e-9);
    // Picking the tool again starts from a corner.
    app.keys_typed("r");
    app.click(dvec3(-1., -1., 0.));
    app.measure("0.5;0.5", dvec3(-0.7, -0.8, 0.));
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(dvec3(-1., -1., 0.)) < 0.01));
}

#[test]
fn a_point_above_makes_an_upright_rectangle() {
    let mut app = cube();
    app.keys_typed("r");
    app.click(dvec3(3., 0., 0.));
    app.lock = Some(1);
    app.measure("1;1", dvec3(3.5, 0., 0.7));
    assert!(app.doc.model.faces().any(|(_, f)| f.n.y.abs() > 0.99 && (app.doc.model.area(f) - 1.).abs() < 1e-9));
    app.step(true);
    // From the end of a line to a corner of the box, both in the plane of its front.
    app.edit(|m| m.draw(&[(dvec3(3., 0., 0.), dvec3(3., -1., 0.))], false));
    app.click(dvec3(3., 0., 0.));
    app.click(dvec3(2., 0., 2.));
    let m = &app.doc.model;
    assert!(m.faces().any(|(_, f)| f.n.y.abs() > 0.99 && (m.area(f) - 2.).abs() < 1e-9));
}

#[test]
fn rotated_rectangles() {
    let mut app = with("Rotated rectangle");
    app.click(dvec3(0., 0., 0.));
    app.click(dvec3(1., 1., 0.));
    app.measure("2;30", dvec3(0.5, 1.5, 0.));
    assert_eq!(counts(&app), (4, 1));
    near(area(&app), 2. * 2f64.sqrt());
    near(size(&app).z, 1.0);
    app.measure("1;90", dvec3(2., 2., 0.));
    near(size(&app).z, 1.0);
    near(area(&app), 2f64.sqrt());
    app.measure("0.5", dvec3(2., 2., 0.));
    near(size(&app).z, 0.5);
    assert_eq!(app.undo.len(), 1);
    // The first side can be typed as well, and the slope snaps to level.
    let mut app = with("Rotated rectangle");
    app.click(DVec3::ZERO);
    app.measure("2", dvec3(1., 0., 0.));
    app.hover(dvec3(2., 1.0, 0.));
    app.click(dvec3(2., 1.0, 0.));
    sized(&app, 2., 1., 0.);
}

// ---- polygons and circles ----------------------------------------------------------------

#[test]
fn polygons_inside_and_outside() {
    let mut app = with("Polygon");
    app.measure("8", DVec3::ZERO);
    app.click(DVec3::ZERO);
    app.measure("1", dvec3(1., 0., 0.));
    assert_eq!(counts(&app), (8, 1));
    // No curve: extruding gives sharp edges.
    assert!(app.doc.model.edges().all(|(_, e)| !e.curve));
    near(area(&app), 4.0 * (TAU / 8.).sin());
    app.measure("6s", dvec3(3., 3., 0.));
    assert_eq!(counts(&app), (6, 1));
    app.step(true);
    ctrl(&mut app);
    app.click(DVec3::ZERO);
    app.click(dvec3(1.5, 0., 0.));
    near(area(&app), 6.0 * 2.25 * (PI / 6.).tan());
    assert_eq!(app.undo.len(), 1);
}

#[test]
fn segments_change_with_ctrl_plus_and_minus() {
    let mut app = with("Circle");
    app.click(DVec3::ZERO);
    app.measure("1", dvec3(1., 0., 0.));
    assert!(app.change_segments(1) && app.change_segments(1));
    assert_eq!(app.doc.model.edges().count(), 26);
    assert!(app.change_segments(-1));
    assert_eq!((app.doc.model.edges().count(), app.undo.len()), (25, 1));
    // The next one keeps the number.
    app.click(dvec3(3., 0., 0.));
    app.measure("0.5", dvec3(3.5, 0., 0.));
    assert_eq!(app.doc.model.edges().count(), 50);
    app.keys_typed("r");
    assert!(!app.change_segments(1));
}

// ---- arcs ----------------------------------------------------------------------------------

#[test]
fn two_point_arc_with_typed_values() {
    let mut app = with("2-point arc");
    app.keys_typed("a");
    app.click(DVec3::ZERO);
    app.measure("2", dvec3(1., 0., 0.));
    app.measure("0.5", dvec3(1., 1.2, 0.));
    assert_eq!(counts(&app), (12, 0));
    // Three points give the circle: r = (1 + 0.25) / (2 * 0.5).
    round(&app, dvec3(1., -0.75, 0.), 1.25);
    let over = dvec3(3., 2., 0.);
    app.measure("1.25r", over);
    round(&app, dvec3(1., -0.75, 0.), 1.25);
    app.measure("1", over);
    round(&app, dvec3(1., 0., 0.), 1.0);
    app.measure("24s", over);
    assert_eq!(counts(&app).0, 24);
    app.measure("24c", over);
    assert_eq!(counts(&app).0, 12);
    app.measure("0.9r", over);
    assert!(!app.note.is_empty());
    app.measure("-0.5", over);
    round(&app, dvec3(1., 0.75, 0.), 1.25);
    assert_eq!(app.undo.len(), 1);
    // A chord across it closes a face.
    app.keys_typed("l");
    app.click(DVec3::ZERO);
    app.click(dvec3(2., 0., 0.));
    assert_eq!(counts(&app), (13, 1));
}

#[test]
fn half_circles_and_arcs_across_a_face() {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("2;2", dvec3(1., 1., 0.));
    app.keys_typed("a");
    app.click(DVec3::ZERO);
    app.click(dvec3(2., 0., 0.));
    app.click(dvec3(1.0, 1.03, 0.));
    round(&app, dvec3(1., 0., 0.), 1.0);
    assert_eq!(counts(&app), (16, 2));
}

#[test]
fn arcs_continue_edges_and_each_other() {
    let mut app = with("Line");
    app.click(DVec3::ZERO);
    app.click(dvec3(1., 0., 0.));
    app.set_tool(tool("2-point arc"));
    app.click(dvec3(1., 0., 0.));
    let end = dvec3(2., 1., 0.);
    app.click(end);
    app.clicks(end, 2);
    // Tangent to the line: a quarter circle about (1, 1).
    round(&app, dvec3(1., 1., 0.), 1.0);
    assert!(!app.tool().busy());
    // In a chain every click ends an arc; the curve's own tangent is used, not its last segment's.
    alt(&mut app);
    app.click(end);
    app.click(dvec3(1., 2., 0.));
    app.click(dvec3(0., 1., 0.));
    assert!(app.tool().busy());
    round(&app, dvec3(1., 1., 0.), 1.0);
    assert_eq!(app.undo.len(), 4);
}

#[test]
fn rounding_corners() {
    let mut app = App::headless();
    app.click(DVec3::ZERO);
    app.measure("3;2", dvec3(1., 1., 0.));
    app.keys_typed("a");
    app.click(dvec3(0.5, 0., 0.));
    let b = dvec3(0., 0.52, 0.);
    app.click(b);
    app.clicks(b, 2);
    round(&app, dvec3(0.5, 0.5, 0.), 0.5);
    assert_eq!(counts(&app), (16, 1));
    let cut = |r: f64| r * r - 12. * r * r * 0.5 * (FRAC_PI_2 / 12.).sin();
    near(area(&app), 6. - cut(0.5));
    // Another radius, still one step, and the same again at another corner.
    app.measure("0.8r", dvec3(1.5, 1., 0.));
    near(area(&app), 6. - cut(0.8));
    assert_eq!(app.undo.len(), 2);
    app.measure("5", dvec3(1.5, 1., 0.));
    assert!(!app.note.is_empty());
    app.measure("0.4", dvec3(1.5, 1., 0.));
    app.clicks(dvec3(2.9, 1.9, 0.), 1);
    app.clicks(dvec3(2.9, 1.9, 0.), 2);
    near(area(&app), 6. - 2. * cut(0.4));
    assert_eq!((counts(&app), app.undo.len()), ((28, 1), 3));
}

#[test]
fn arcs_and_pies_about_a_centre() {
    let mut app = with("Pie");
    app.click(DVec3::ZERO);
    app.measure("1.5", dvec3(1., 0., 0.));
    app.click(dvec3(0., 1.2, 0.));
    assert_eq!(counts(&app), (14, 1));
    let slice = |r: f64, a: f64| 12. * 0.5 * r * r * (a / 12.).sin();
    near(area(&app), slice(1.5, FRAC_PI_2));
    let over = dvec3(3., 3., 0.);
    app.measure("120", over);
    near(area(&app), slice(1.5, TAU / 3.));
    app.measure("1r", over);
    near(area(&app), slice(1., TAU / 3.));
    app.measure("360", over);
    near(area(&app), slice(1., TAU));
    assert_eq!((counts(&app), app.undo.len()), ((12, 1), 1));

    let mut app = with("Arc (from centre)");
    app.click(DVec3::ZERO);
    app.measure("1", dvec3(1., 0., 0.));
    // The long way round, clockwise.
    for a in [-0.8, -1.6, -2.4, -3.2, -4.0, -4.68] {
        app.hover(dvec3(f64::cos(a), f64::sin(a), 0.) * 1.2);
    }
    let a: f64 = -4.68;
    app.click(dvec3(a.cos(), a.sin(), 0.) * 1.2);
    assert_eq!(counts(&app), (12, 0));
    let pts = curve(&app);
    assert_eq!(pts.len(), 13);
    // It passes below and on the left, and ends on top.
    assert!(pts.iter().any(|p| p.distance(dvec3(0., -1., 0.)) < 0.2) && pts.iter().any(|p| p.distance(DVec3::Y) < 1e-9));
}

#[test]
fn arcs_through_three_points() {
    let mut app = with("3-point arc");
    app.click(dvec3(1., 0., 0.));
    app.click(dvec3(0., 1.004, 0.));
    app.click(dvec3(-1., 0., 0.));
    // Within the accuracy of a pixel.
    assert!(curve(&app).iter().all(|p| (p.distance(dvec3(0., 0.004, 0.)) - 1.).abs() < 0.01));
    app.measure("90", dvec3(2., 2., 0.));
    assert_eq!(counts(&app), (12, 0));
    let y = curve(&app).iter().map(|p| p.y).fold(0., f64::max);
    assert!((0.99..1.01).contains(&y));
}

#[test]
fn freehand_curves() {
    let mut app = with("Freehand");
    let at = |i: usize| {
        let a = i as f64 / 40. * TAU;
        dvec3(1. + 0.8 * a.cos(), 1. + 0.8 * a.sin(), 0.)
    };
    let draw = |app: &mut App, n: usize| {
        let e = app.at(at(0));
        app.pointer_moved(&e);
        app.pointer_down(&e);
        (1..=n).for_each(|i| app.hover(at(i)));
        let e = app.at(at(n));
        app.pointer_up(e, 1);
    };
    draw(&mut app, 40);
    let (n, faces) = counts(&app);
    assert_eq!(faces, 1);
    assert!((8..=40).contains(&n), "{n}");
    assert!((area(&app) / (PI * 0.64) - 1.).abs() < 0.05);
    assert!(app.doc.model.edges().all(|(_, e)| e.curve));
    app.change_segments(-1);
    assert_eq!(counts(&app), (n - (n / 12).max(1), 1));
    app.measure("300s", at(3));
    assert!((38..=40).contains(&counts(&app).0));
    app.measure("3s", at(3));
    assert_eq!((counts(&app), app.undo.len()), ((3, 1), 1));
    app.step(true);
    // Scribbling on the spot, or a mere click, draws nothing.
    let e = app.at(at(0));
    app.pointer_down(&e);
    for d in [5., -5., 5., -5., 5., -5., 5., 0.] {
        let e = app.pointer(e.pos + eframe::egui::vec2(d, 0.), Modifiers::NONE);
        app.pointer_moved(&e);
    }
    app.pointer_up(e, 1);
    draw(&mut app, 0);
    assert_eq!(counts(&app), (0, 0));
    draw(&mut app, 20);
    assert_eq!(counts(&app).1, 0);
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(at(0)) < 1e-6));
}

// ---- push/pull ---------------------------------------------------------------------------------

#[test]
fn pulling_a_new_storey_and_stretching() {
    let mut app = cube();
    let top = dvec3(0.9, 1.2, 2.);
    ctrl(&mut app);
    app.click(top);
    app.measure("1", top);
    assert_eq!((app.doc.model.faces().count(), app.undo.len()), (11, 3));
    // It stays that way for a double click: another storey.
    let top = dvec3(0.9, 1.2, 3.);
    app.click(top);
    app.clicks(top, 2);
    assert_eq!(app.doc.model.faces().count(), 16);
    // Toggled in the middle of a pull.
    let top = dvec3(0.9, 1.2, 4.);
    app.click(top);
    app.hover(top + DVec3::Z * 0.5);
    ctrl(&mut app);
    assert_eq!(app.doc.model.faces().count(), 16);
    app.cancel();
    near(size(&app).z, 4.0);

    // A slanted wall is dragged along.
    let mut app = cube();
    app.edit(|m| {
        let v = m.verts().filter(|(_, p)| p.z > 1. && p.x > 1.).map(|x| x.0).collect();
        m.translate(&v, dvec3(-1., 0., 0.));
    });
    alt(&mut app);
    app.click(dvec3(0.4, 1.2, 2.));
    app.measure("2", dvec3(0.4, 1.2, 2.));
    assert_eq!(app.doc.model.faces().count(), 6);
    near(app.doc.model.volume().unwrap(), 2. * (2. + 1.) / 2. * 4.);
}

#[test]
fn matching_heights() {
    // A lower and a higher box next to each other.
    let mut app = cube();
    app.keys_typed("r");
    app.click(dvec3(-1.5, 0., 0.));
    app.measure("1;2", dvec3(-2.2, 1., 0.));
    app.keys_typed("p");
    app.click(dvec3(-2.0, 0.8, 0.));
    app.measure("1", dvec3(-2.0, 0.8, 0.));
    let low = dvec3(-2.0, 0.8, 1.);
    for on in [dvec3(1.1, 0.8, 2.), dvec3(0.7, 0., 2.), dvec3(0., 0., 2.)] {
        app.click(low);
        app.hover(on);
        let b = app.doc.model.bounds().unwrap();
        near(app.doc.model.verts().filter(|(_, p)| p.x < -1.).map(|(_, p)| p.z).fold(0., f64::max), 2.0);
        near(b.1.z, 2.0);
        app.cancel();
    }
    // A face far below, seen behind the box, is not what a pull upwards means.
    app.edit(|m| {
        let c = [dvec3(-9., -9., -1.), dvec3(9., -9., -1.), dvec3(9., 9., -1.), dvec3(-9., 9., -1.)];
        m.draw(&(0..4).map(|i| (c[i], c[(i + 1) % 4])).collect::<Vec<_>>(), false);
    });
    let top = dvec3(0.9, 1.2, 2.);
    app.click(top);
    app.hover(top + DVec3::Z * 0.7);
    near(app.doc.model.bounds().unwrap().1.z, 2.7);
    app.cancel();
}

#[test]
fn selected_and_curved_faces() {
    let mut app = cube();
    app.keys_typed(" ");
    app.click(dvec3(0.9, 1.2, 2.));
    app.keys_typed("p");
    // The click is on a side, which stays where it is.
    app.click(dvec3(0., 1.1, 0.9));
    app.measure("1", dvec3(0., 1.1, 1.3));
    sized(&app, 2., 2., 3.);
    assert_eq!(app.selected_faces().len(), 1);
    // The moved face remains selected.
    app.click(dvec3(0., 1.1, 0.9));
    app.measure("0.5", dvec3(0., 1.1, 1.3));
    sized(&app, 2., 2., 3.5);

    let mut app = with("Circle");
    app.click(DVec3::ZERO);
    app.measure("1", dvec3(1., 0., 0.));
    app.keys_typed("p");
    app.click(dvec3(0.1, 0.1, 0.));
    app.measure("2", dvec3(0.1, 0.1, 0.));
    let before = app.undo.len();
    app.click(dvec3(-0.97, -0.13, 1.));
    assert!(!app.tool().busy() && app.note.contains("Eğri"));
    assert_eq!(app.undo.len(), before);
}

#[test]
fn pushing_through_stops_and_says_so() {
    let mut app = cube();
    app.keys_typed("r");
    app.click(dvec3(0.5, 0.5, 2.));
    app.measure("1;1", dvec3(1., 1., 2.));
    app.keys_typed("p");
    app.click(dvec3(0.9, 1.2, 2.));
    app.measure("-7", dvec3(0.9, 1.2, 2.));
    near(app.doc.model.volume().unwrap(), 6.0);
    assert!(app.note.contains(&app.unit.fmt(2.0)));
}

// ---- follow me -----------------------------------------------------------------------------------

fn sheet(m: &mut Model, pts: &[DVec3]) {
    m.draw(&(0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect::<Vec<_>>(), false);
}
/// A box with a small upright profile outside its upper front edge.
fn shelf() -> (App, DVec3) {
    let mut app = cube();
    app.edit(|m| sheet(m, &[dvec3(0., 0., 1.7), dvec3(0., -0.3, 1.7), dvec3(0., -0.3, 2.), dvec3(0., 0., 2.)]));
    app.set_tool(tool("Follow Me"));
    (app, dvec3(0., -0.13, 1.86))
}

#[test]
fn a_moulding_round_a_selected_top() {
    let (mut app, profile) = shelf();
    app.keys_typed(" ");
    app.click(dvec3(0.9, 1.2, 2.));
    app.set_tool(tool("Follow Me"));
    let n = app.undo.len();
    app.click(profile);
    // Around the box, plus the mitred corners.
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (8. + 4. * 0.3));
    assert!(!app.tool().busy());
    app.step(true);
    assert_eq!((app.undo.len(), app.doc.model.faces().count()), (n, 7));
    // A profile that lies in the path's plane is refused, and says why.
    app.edit(|m| sheet(m, &[dvec3(3., 0., 2.), dvec3(4., 0., 2.), dvec3(4., 1., 2.), dvec3(3., 1., 2.)]));
    app.keys_typed(" ");
    app.click(dvec3(0.9, 1.2, 2.));
    app.set_tool(tool("Follow Me"));
    app.click(dvec3(3.4, 0.6, 2.));
    assert!(app.note.contains("paralel"));
    assert_eq!(app.undo.len(), n + 1);
}

#[test]
fn dragging_a_profile_along_edges() {
    let (mut app, profile) = shelf();
    let start = app.doc.model.clone();
    app.click(profile);
    assert!(app.tool().busy());
    // Along the front edge, then up to the middle of the next.
    app.hover(dvec3(1.2, 0., 2.));
    near(app.doc.model.bounds().unwrap().0.y, -0.3);
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * 1.2);
    app.hover(dvec3(2., 1.0, 2.));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (2. + 1. + 0.3));
    // Back again.
    app.hover(dvec3(1.2, 0., 2.));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * 1.2);
    app.cancel();
    assert_eq!(serde_json::to_string(&app.doc.model).unwrap(), serde_json::to_string(&start).unwrap());
    // Alt takes the outline of a face.
    let n = app.undo.len();
    app.click(profile);
    move_with(&mut app, dvec3(0.9, 1.2, 2.), Modifiers::ALT);
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (8. + 4. * 0.3));
    app.click(dvec3(0.9, 1.2, 2.));
    assert_eq!(app.undo.len(), n + 1);
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (8. + 4. * 0.3));
}

#[test]
fn a_sweep_of_typed_length() {
    let (mut app, profile) = shelf();
    let n = app.undo.len();
    app.click(profile);
    app.hover(dvec3(2., 1.0, 2.));
    // All of the second edge can be had, though the pointer is half way along it.
    app.measure("3.5", dvec3(2., 1.0, 2.));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (3.5 + 0.3));
    assert_eq!((app.undo.len(), app.tool().busy()), (n + 1, false));
    // Again, shorter; what cannot be leaves it as it was.
    assert!(app.retype("1.25"));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * 1.25);
    assert!(!app.retype("4.5") && app.note.contains(&app.unit.fmt(4.0)));
    assert!(!app.retype("-1") && !app.retype("x"));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * 1.25);
    assert_eq!(app.undo.len(), n + 1);
    app.step(true);
    assert_eq!(app.doc.model.faces().count(), 7);
    // Ended with a click half way along the second edge, it can still go further.
    app.click(profile);
    app.hover(dvec3(2., 1.0, 2.));
    app.click(dvec3(2., 1.0, 2.));
    let v = app.doc.model.volume().unwrap();
    assert!((v - 8. - 0.09 * 3.3).abs() < 0.01, "{v}");
    app.measure("3.5", dvec3(2., 1.0, 2.));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (3.5 + 0.3));
    app.measure("4.5", dvec3(2., 1.0, 2.));
    assert!(app.note.contains(&app.unit.fmt(4.0)), "{}", app.note);
    app.step(true);
    assert_eq!(app.doc.model.faces().count(), 7);
    // All the way round a selected face, and then only so far.
    app.keys_typed(" ");
    app.click(dvec3(0.9, 1.2, 2.));
    app.set_tool(tool("Follow Me"));
    app.click(profile);
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (8. + 4. * 0.3));
    assert!(app.retype("2"));
    let v = app.doc.model.volume().unwrap();
    assert!((v - 8. - 0.09 * 2.).abs() < 1e-9 || (v - 8. - 0.09 * 2.3).abs() < 1e-9, "{v}");
    assert!(app.retype("8"));
    near(app.doc.model.volume().unwrap(), 8. + 0.09 * (8. + 4. * 0.3));
}

// ---- everything inside a turned, stretched and mirrored group ----------------------------------------

/// Runs with the group open; local coordinates are those of the box in it.
fn inside() -> App {
    let mut app = skewed();
    app.open_group(0);
    app
}

#[test]
fn arcs_are_round_inside_a_skewed_group() {
    let top = |x, y| dvec3(x, y, 2.);
    let mut app = inside();
    let f = app.frame();
    app.keys_typed("a");
    app.click(top(0.4, 0.5));
    app.click(top(1.6, 0.5));
    app.measure("0.2", top(1.0, 0.9));
    let (a, b) = (f.world(top(0.4, 0.5)), f.world(top(1.6, 0.5)));
    let pts = curve(&app);
    assert_eq!(pts.len(), 13);
    // Same distance from a point below the chord, by the chord's length and the bulge.
    let half = a.distance(b) / 2.;
    let r = (half * half + 0.04) / 0.4;
    let mid = pts.iter().max_by(|p, q| (**p - a).cross(b - a).length().total_cmp(&(**q - a).cross(b - a).length())).unwrap();
    near(mid.distance((a + b) / 2.), 0.2);
    let c = *mid + ((a + b) / 2. - *mid).normalize() * r;
    // The ends were clicked, so they are accurate to a pixel only.
    assert!(pts.iter().all(|p| (p.distance(c) - r).abs() < 0.01));
    assert!(pts.iter().all(|p| (f.local(*p).z - 2.).abs() < 1e-9));

    // A rounded corner: tangent in the world to both sides.
    let mut app = inside();
    app.keys_typed("a");
    app.click(top(1., 0.));
    let d = f.dist(top(1., 0.), top(0., 0.));
    let b = DVec3::Y * f.along(DVec3::Y, d).unwrap().length() + DVec3::Z * 2.;
    app.click(b);
    app.clicks(b, 2);
    let pts = curve(&app);
    assert_eq!(pts.len(), 13);
    let far = f.world(top(0., 0.));
    let c = f.world(top(1., 0.)) + (f.world(b) - far);
    pts.iter().for_each(|p| near(p.distance(c), d));
    // The corner belongs to the box's walls too, so it is still there. Pushing it rounds the box.
    assert_eq!(app.doc.model.faces().count(), 7);
    app.keys_typed("p");
    app.click(top(0.12, 0.09));
    app.measure("-9", top(0.12, 0.09));
    let cut = d * d - 12. * 0.5 * d * d * (FRAC_PI_2 / 12.).sin();
    near(f.volume(app.doc.model.volume().unwrap()), 6. - cut * 3.);
}

#[test]
fn polygons_and_rotated_rectangles_inside() {
    let top = |x, y| dvec3(x, y, 2.);
    let mut app = inside();
    app.set_tool(tool("Polygon"));
    ctrl(&mut app);
    app.click(top(0.9, 1.1));
    app.measure("0.2", top(1.2, 1.1));
    let hex = app.doc.model.faces().map(|(_, f)| app.frame().area(f.n, app.doc.model.area(f))).fold(9., f64::min);
    near(hex, 6. * 0.04 * (PI / 6.).tan());

    let mut app = inside();
    let f = app.frame();
    app.set_tool(tool("Rotated rectangle"));
    app.click(top(0.4, 0.4));
    app.click(top(1.1, 1.0));
    app.measure("0.3;90", top(0.9, 1.3));
    let m = &app.doc.model;
    let side = f.dist(top(0.4, 0.4), top(1.1, 1.0));
    let new = m.faces().max_by(|a, b| a.0.cmp(&b.0)).unwrap().1;
    assert!((f.area(new.n, m.area(new)) - 0.3 * side).abs() < 0.01);
    near(size(&app).z, 2.2);
    // Three points and a pie on the same face.
    for name in ["3-point arc", "Pie"] {
        let mut app = inside();
        app.set_tool(tool(name));
        app.click(top(0.8, 0.8));
        app.click(top(1.2, 0.8));
        app.hover(top(1.1, 1.0));
        app.click(top(1.0, 1.1));
        assert_eq!(curve(&app).len(), 13, "{name}");
        assert_eq!(app.doc.model.faces().count(), if name == "Pie" { 7 } else { 6 });
        if name == "Pie" {
            let c = f.world(top(0.8, 0.8));
            let r = curve(&app)[0].distance(c);
            assert!(curve(&app).iter().all(|p| (p.distance(c) - r).abs() < 0.01));
        }
    }
}

#[test]
fn extruding_inside() {
    let top = dvec3(0.7, 1.2, 2.);
    let mut app = inside();
    app.keys_typed("p");
    ctrl(&mut app);
    app.click(top);
    app.measure("0.6", top);
    near(size(&app).z, 2.4);
    assert_eq!(app.doc.model.faces().count(), 11);

    // A strip of world size 0.1 x 0.15 under the top edge, all round.
    let mut app = inside();
    let f = app.frame();
    let (w, h) = (f.along(DVec3::Y, 0.1).unwrap(), f.along(DVec3::Z, 0.15).unwrap());
    let edge = dvec3(0., 0., 2.);
    app.edit(|m| sheet(m, &[edge, edge - h, edge - h - w, edge - w]));
    app.keys_typed(" ");
    app.click(top);
    app.set_tool(tool("Follow Me"));
    let profile = edge - (h + w) * 0.47;
    app.click(profile);
    let around: f64 = 2. * (f.len(DVec3::X * 2.) + f.len(DVec3::Y * 2.));
    near(f.volume(app.doc.model.volume().unwrap()), 6. + 0.015 * (around + 0.4));
    // The same by dragging along one edge.
    app.step(true);
    app.set_tool(tool("Follow Me"));
    app.sel.clear();
    app.click(profile);
    app.hover(dvec3(2., 0., 2.) - DVec3::X * 1e-6);
    near(f.volume(app.doc.model.volume().unwrap()), 6. + 0.015 * f.len(DVec3::X * 2.));
    app.click(dvec3(2., 0., 2.));
    app.exit_group();
    near(app.doc.insts[0].xf.matrix3.determinant().abs(), DAffine3::from_scale(dvec3(0.5, 1., 1.5)).matrix3.determinant());
}

#[test]
fn an_edge_dropped_on_the_ground() {
    let mut app = cube();
    app.keys_typed("m");
    app.click(dvec3(0.9, 0., 2.));
    app.measure("<0;0.9;-2>", dvec3(0.9, 1., 2.));
    assert_eq!(counts(&app), (9, 5));
    near(app.doc.model.volume().unwrap(), 2.2);
}

#[test]
fn the_ground_stays_in_reach_while_an_edge_is_dragged_there() {
    let mut app = cube();
    app.keys_typed("m");
    app.click(dvec3(0.9, 0., 2.));
    for i in 0..4 {
        app.hover(dvec3(0., 0.7 + 0.001 * i as f64, 0.));
        near(app.doc.model.bounds().unwrap().0.z, 0.0);
    }
    app.click(dvec3(0., 0.7, 0.));
    assert_eq!(counts(&app), (9, 5));
    assert!((app.doc.model.volume().unwrap() - 2.6).abs() < 0.01);
    app.step(true);
    near(app.doc.model.volume().unwrap(), 8.0);
}

/// Sizes of the visible curves, ascending.
fn curves(app: &App) -> Vec<usize> {
    let mut n = std::collections::HashMap::new();
    for (_, e) in app.doc.model.edges().filter(|(_, e)| e.curve) {
        assert!(e.group > 0 && !e.soft);
        *n.entry(e.group).or_insert(0) += 1;
    }
    let mut v: Vec<usize> = n.into_values().collect();
    v.sort_unstable();
    v
}

#[test]
fn curves_stay_whole() {
    // An arc of its own, a circle, and what extruding makes of it.
    let mut app = with("3-point arc");
    app.click(dvec3(-3., 0., 0.));
    app.click(dvec3(-2., 1., 0.));
    app.click(dvec3(-1., 0., 0.));
    app.keys_typed("c");
    app.click(dvec3(2., 0., 0.));
    app.measure("1", dvec3(3., 0., 0.));
    assert_eq!(curves(&app), [12, 24]);
    app.keys_typed("p");
    app.click(dvec3(2.1, 0.1, 0.));
    app.measure("1", dvec3(2.1, 0.1, 0.));
    assert_eq!(curves(&app), [12, 24, 24]);

    // A bar along an arc: its long sides are four arcs. One click selects the path.
    let mut app = with("2-point arc");
    app.click(DVec3::ZERO);
    app.measure("4", dvec3(1., 0., 0.));
    app.measure("1", dvec3(2., 1., 0.));
    app.edit(|m| sheet(m, &[dvec3(0., -0.1, -0.1), dvec3(0., 0.1, -0.1), dvec3(0., 0.1, 0.1), dvec3(0., -0.1, 0.1)]));
    app.keys_typed(" ");
    app.click(dvec3(2., 1., 0.));
    assert_eq!(app.sel.len(), 12);
    app.set_tool(tool("Follow Me"));
    app.click(dvec3(0., 0.04, 0.05));
    // Flat above and below, twelve sides each way, two ends; the path itself stays.
    assert_eq!((app.doc.model.faces().count(), curves(&app)), (28, vec![12; 5]));
}
