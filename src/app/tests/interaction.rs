//! Inference, picking and the tools that act on whole entities.

use super::*;
use crate::app::infer::{Lines, Thing};
use crate::app::selection::{Parts, Pick};
use crate::app::snap::{Kind, Rel, Snap};
use crate::geom::Plane;
use tools::{lasso, select};

const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const BOTH: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

impl App {
    /// Rests the pointer on a point long enough to make a reference.
    fn rest_on(&mut self, p: DVec3) -> Snap {
        let e = self.at(p);
        self.notice(&e, 0.0);
        self.notice(&e, 1.0);
        e.snap
    }
    fn see(&mut self, p: DVec3) -> Snap {
        self.at(p).snap
    }
    fn at_with(&mut self, p: DVec3, m: Modifiers) -> Pointer {
        Pointer { mods: m, ..self.at(p) }
    }
    pub fn click_with(&mut self, p: DVec3, m: Modifiers) {
        self.stroke(&[p], m);
    }
    /// Presses at the first point, moves through all, and lets go.
    fn stroke(&mut self, pts: &[DVec3], m: Modifiers) {
        let e = self.at_with(pts[0], m);
        self.pointer_down(&e);
        for p in pts {
            let e = self.at_with(*p, m);
            self.pointer_moved(&e);
        }
        let e = self.at_with(pts[pts.len() - 1], m);
        self.pointer_up(e, 1);
        self.settle();
    }
    fn line(&mut self, pts: &[DVec3]) {
        let segs: Vec<_> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        self.edit(|m| m.draw(&segs, false));
        self.settle();
    }
    fn counts(&self) -> (usize, usize, usize) {
        let p = Parts::of(&self.sel);
        (p.faces.len(), p.edges.len(), p.insts.len())
    }
    fn shift(&mut self, down: bool, p: DVec3) {
        let e = self.at(p);
        self.hold(down, &e);
    }
}

fn close(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-9, "{a} != {b}");
}
/// On the ground, seen from the default camera.
fn ground(x: f64, y: f64) -> DVec3 {
    dvec3(x, y, 0.)
}
/// A circle of radius 0.5 around (1, 1) on the ground, or a cylinder on it.
fn round(height: f64) -> App {
    let mut app = App::headless();
    app.keys_typed("c");
    app.click(ground(1., 1.));
    app.measure("0.5", ground(1.5, 1.));
    if height > 0.0 {
        app.edit(|m| _ = m.push_pull(0, height));
    }
    app.keys_typed(" ");
    app.fit();
    app
}

// ---- inference ------------------------------------------------------------------

#[test]
fn points_line_up_with_hovered_ones() {
    let mut app = App::headless();
    app.line(&[ground(2., 0.5), ground(2., 1.5)]);
    app.keys_typed("l");
    assert_eq!(app.see(ground(0.5, 1.5)).kind, Kind::Free);
    assert_eq!(app.rest_on(ground(2., 1.5)).kind, Kind::End);
    // Next to the line through it, but not on it.
    let s = app.see(ground(0.5, 1.51));
    assert_eq!(s.kind, Kind::From(0));
    assert!((s.p.y - 1.5).abs() < 1e-9 && s.p.z.abs() < 1e-9);
    // Along Y from a start point, exactly as far as the hovered corner is.
    app.click(ground(0.5, 0.2));
    let from = app.tool().snapping().anchor.unwrap();
    let s = app.see(dvec3(from.x, 1.52, 0.));
    assert_eq!(s.kind, Kind::Axis(1));
    close(s.p, dvec3(from.x, 1.5, 0.));
    close(s.via.from[0].unwrap().0, ground(2., 1.5));
    // Esc forgets.
    app.cancel();
    assert_eq!(app.see(ground(0.5, 1.51)).kind, Kind::Free);
}

#[test]
fn passing_over_something_does_not_make_it_a_reference() {
    let mut app = App::headless();
    app.line(&[ground(2., 0.5), ground(2., 1.5)]);
    app.keys_typed("l");
    let e = app.at(ground(2., 1.5));
    assert!(app.notice(&e, 0.0).is_some());
    assert!(app.notice(&e, 0.1).is_some());
    let away = app.at(ground(0.5, 0.2));
    app.notice(&away, 0.2);
    app.notice(&e, 5.0);
    assert_eq!(app.see(ground(0.5, 1.51)).kind, Kind::Free);
    assert_eq!(app.notice(&e, 6.0), None);
    assert_eq!(app.see(ground(0.5, 1.51)).kind, Kind::From(0));
}

#[test]
fn directions_relate_to_a_hovered_edge() {
    let mut app = App::headless();
    let (a, b) = (ground(1.5, 0.3), ground(2.5, 0.9));
    let u = (b - a).normalize();
    app.line(&[a, b]);
    app.keys_typed("l");
    app.click(ground(0.4, 1.0));
    let from = app.tool().snapping().anchor.unwrap();
    let (along, square) = (from + u * 1.3, from + DVec3::Z.cross(u) * 0.8);
    assert_eq!(app.see(along).kind, Kind::Free);
    assert_eq!(app.rest_on(a + u * 0.4).kind, Kind::Edge);
    let s = app.see(along);
    assert_eq!(s.kind, Kind::Along(Rel::Parallel));
    assert!((s.p - from).cross(u).length() < 1e-9);
    let s = app.see(square);
    assert_eq!(s.kind, Kind::Along(Rel::Perpendicular));
    assert!((s.p - from).dot(u).abs() < 1e-9);
    assert_eq!(s.via.edge, Some([a, b]));
    // Alt: no lines at all, then these only, then everything again.
    app.with_tool(|t, app| t.alt(app));
    assert_eq!(app.see(along).kind, Kind::Free);
    assert_eq!(app.see(from + DVec3::Y * 0.7).kind, Kind::Free);
    app.with_tool(|t, app| t.alt(app));
    assert_eq!(app.see(along).kind, Kind::Along(Rel::Parallel));
    assert_ne!(app.see(from + DVec3::Y * 0.7).kind, Kind::Axis(1));
    app.with_tool(|t, app| t.alt(app));
    assert_eq!(app.see(from + DVec3::Y * 0.7).kind, Kind::Axis(1));
    app.with_tool(|t, app| t.alt(app));
    app.keys_typed("r");
    assert_eq!(app.infer.lines, Lines::All);
}

#[test]
fn a_midpoint_stands_for_its_edge() {
    let mut app = cube();
    app.fit();
    let (a, b) = (dvec3(0.4, 0.9, 2.), dvec3(1.3, 1.5, 2.));
    app.line(&[a, b]);
    app.keys_typed("l");
    app.click(dvec3(0.9, 0.4, 2.));
    let from = app.tool().snapping().anchor.unwrap();
    assert_eq!(app.rest_on((a + b) * 0.5).kind, Kind::Mid);
    let u = (b - a).normalize();
    assert_eq!(app.see(from + u * 0.5).kind, Kind::Along(Rel::Parallel));
    // Thinking for a while over the face drawn on does not lose the edge; another face does.
    let plain = (0..40).map(|i| dvec3(1.2 + 0.013 * i as f64, 0.5 + 0.031 * i as f64, 2.));
    let plain = plain.into_iter().find(|p| app.see(*p).kind == Kind::Face).unwrap();
    app.rest_on(plain);
    app.lock_relation();
    assert_eq!(app.see(from + DVec3::X * 0.5).kind, Kind::Along(Rel::Parallel));
    app.lock_relation();
    app.lock_relation();
    assert_eq!(app.rest_on(dvec3(1.2, 0., 0.7)).kind, Kind::Face);
    app.lock_relation();
    let s = app.see(from + DVec3::X * 0.5);
    assert!(s.kind != Kind::Along(Rel::Parallel) && (s.p.y - from.y).abs() < 1e-9);
}

#[test]
fn lines_continue_and_leave_edges_square() {
    let mut app = App::headless();
    let (a, b) = (ground(0.5, 0.3), ground(1.5, 0.9));
    let u = (b - a).normalize();
    app.line(&[a, b]);
    app.keys_typed("l");
    // Starting at the end is enough, without any waiting.
    app.click(b);
    let s = app.see(b + u * 0.7);
    assert_eq!(s.kind, Kind::Along(Rel::Extension));
    assert!((s.p - b).cross(u).length() < 1e-9);
    let s = app.see(b + DVec3::Z.cross(u) * 0.7);
    assert_eq!(s.kind, Kind::Along(Rel::Perpendicular));
    // The foot of the perpendicular on an edge just under the pointer.
    app.cancel();
    app.click(ground(0.7, 1.4));
    let from = app.tool().snapping().anchor.unwrap();
    let foot = a + u * (from - a).dot(u);
    let s = app.see(foot + u * 0.02);
    assert_eq!(s.kind, Kind::Along(Rel::Perpendicular));
    close(s.p, foot);
}

#[test]
fn square_to_a_slanted_face() {
    let mut app = cube();
    // One edge of the top lifted: a sloping roof.
    let ids: HashSet<u32> = app.doc.model.verts().filter(|(_, p)| p.z > 1. && p.x < 1.).map(|x| x.0).collect();
    app.edit(|m| m.translate(&ids, DVec3::Z));
    app.fit();
    let n = dvec3(1., 0., 2.).normalize();
    app.keys_typed("l");
    app.click(dvec3(0.8, 1.1, 2.6));
    let from = app.tool().snapping().anchor.unwrap();
    assert!((from - dvec3(2., 0., 2.)).dot(n).abs() < 1e-9);
    let s = app.see(from + n * 0.8);
    assert_eq!(s.kind, Kind::Along(Rel::Normal));
    assert!((s.p - from).cross(n).length() < 1e-9);
    // Held with Shift it stays while the pointer is elsewhere.
    app.shift(true, from + n * 0.8);
    let s = app.see(from + dvec3(0.5, 0.5, 1.0));
    assert!(s.via.locked && (s.p - from).cross(n).length() < 1e-9);
    app.shift(false, from);
    assert!(!app.see(from + n * 0.8).via.locked);
}

#[test]
fn centres_show_after_hovering_the_rim() {
    let mut app = round(0.0);
    let (lo, hi) = app.doc.model.bounds().unwrap();
    let middle = (lo + hi) * 0.5;
    app.keys_typed("l");
    assert_eq!(app.see(middle).kind, Kind::Face);
    let e = app.doc.model.edges().next().unwrap().1;
    let on = app.doc.model.v(e.a).lerp(app.doc.model.v(e.b), 0.25);
    assert_eq!(app.rest_on(on).kind, Kind::Edge);
    let s = app.see(ground(1.002, 1.));
    assert_eq!(s.kind, Kind::Center);
    // A corner of the rim does it, too.
    let corner = app.doc.model.v(app.doc.model.edges().next().unwrap().1.a);
    app.infer.forget();
    app.rest_on(corner);
    assert_eq!(app.see(ground(1.002, 1.)).kind, Kind::Center);
    close(s.p, middle);

    // The same from outside a group that is turned and stretched evenly.
    app.select_all();
    app.make_group(false);
    let xf = DAffine3::from_scale_rotation_translation(DVec3::splat(1.5), DQuat::from_rotation_x(0.4), dvec3(0.5, 0., 0.3));
    app.edit_doc(|d| d.transform_insts(&HashSet::from([0]), &xf));
    app.settle();
    let xf = app.doc.insts[0].xf;
    app.keys_typed("l");
    let (on, c) = (xf.transform_point3(on - lo), xf.transform_point3(middle - lo));
    let s = app.rest_on(on);
    assert_eq!((s.kind, s.via.owner), (Kind::Edge, Some(Item::Inst(0))));
    let s = app.see(c);
    assert_eq!(s.kind, Kind::Center);
    assert!(s.p.distance(c) < 1e-6);
}

#[test]
fn crossings_of_edges_and_faces() {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    // One line across the top edge at the front, one through the top.
    app.line(&[dvec3(0.7, -1., 2.), dvec3(0.7, 0.4, 2.)]);
    app.line(&[dvec3(1.3, 0.8, 1.2), dvec3(1.6, 0.6, 3.2)]);
    app.fit();
    app.keys_typed("l");
    let s = app.see(dvec3(0.7, 0., 2.));
    assert_eq!(s.kind, Kind::Cross);
    close(s.p, dvec3(0.7, 0., 2.));
    let through = dvec3(1.3, 0.8, 1.2).lerp(dvec3(1.6, 0.6, 3.2), 0.4);
    let s = app.see(through);
    assert_eq!(s.kind, Kind::Cross);
    close(s.p, through);
    // Points of the closed group say so.
    let s = app.see(dvec3(2., 0., 2.));
    assert_eq!((s.kind, s.via.owner), (Kind::End, Some(Item::Inst(0))));
}

#[test]
fn a_locked_line_takes_heights_from_elsewhere() {
    let mut app = cube();
    app.fit();
    app.keys_typed("l");
    app.click(ground(-0.6, -0.4));
    let from = app.tool().snapping().anchor.unwrap();
    // Seen going up, kept with Shift, then pointed at a corner of the box.
    app.shift(true, from + DVec3::Z * 0.7);
    let corner = dvec3(2., 0., 2.);
    let s = app.see(corner);
    assert_eq!((s.kind, s.via.locked), (Kind::Axis(2), true));
    close(s.p, from + DVec3::Z * 2.);
    close(s.via.foot.unwrap(), corner);
    // An arrow lock is stronger than Shift, pressed or let go.
    app.lock_axis(0);
    app.shift(false, corner);
    app.shift(true, corner);
    app.shift(false, corner);
    let s = app.see(corner);
    assert_eq!(s.kind, Kind::Axis(0));
    close(s.p, dvec3(2., from.y, 0.));
    app.click(corner);
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(dvec3(2., from.y, 0.)) < 1e-9));
}

#[test]
fn shift_keeps_a_face_or_the_way_to_a_point() {
    let mut app = cube();
    app.fit();
    app.keys_typed("l");
    let top = dvec3(0.6, 0.7, 2.);
    app.click(top);
    let from = app.tool().snapping().anchor.unwrap();
    app.shift(true, dvec3(1.33, 0.95, 2.));
    // Off the edge of the top, still level with it.
    let s = app.see(dvec3(2.6, 0.9, 1.7));
    assert_eq!((s.kind, s.via.locked), (Kind::Face, true));
    assert!((s.p.z - 2.).abs() < 1e-9);
    app.shift(false, top);
    app.shift(true, dvec3(2., 0., 2.));
    let s = app.see(dvec3(1.4, 0.5, 2.));
    assert_eq!(s.kind, Kind::Along(Rel::Through));
    assert!((s.p - from).cross(dvec3(2., 0., 2.) - from).length() < 1e-9);
}

#[test]
fn down_arrow_runs_through_parallel_and_square() {
    let mut app = App::headless();
    let (a, b) = (ground(1.5, 0.3), ground(2.5, 0.9));
    let u = (b - a).normalize();
    app.line(&[a, b]);
    app.keys_typed("l");
    app.lock_relation();
    assert!(app.infer.down().is_none() && !app.note.is_empty());
    app.rest_on(a + u * 0.4);
    // Set before the first click already.
    app.lock_relation();
    app.click(ground(0.4, 1.0));
    let from = app.tool().snapping().anchor.unwrap();
    let elsewhere = ground(0.6, 0.2);
    let s = app.see(elsewhere);
    assert_eq!((s.kind, s.via.locked), (Kind::Along(Rel::Parallel), true));
    assert!((s.p - from).cross(u).length() < 1e-9);
    app.lock_relation();
    assert_eq!(app.see(elsewhere).kind, Kind::Along(Rel::Perpendicular));
    app.lock_relation();
    assert_eq!(app.infer.down(), None);
    // A finished line releases it, like an axis lock.
    app.lock_relation();
    app.measure("0.5", from + u);
    assert_eq!(app.infer.down(), None);
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(from + u * 0.5) < 1e-9));

    // Shapes use the plane of the face hovered last.
    let mut app = cube();
    app.fit();
    app.keys_typed("c");
    assert_eq!(app.rest_on(dvec3(1.1, 0., 0.9)).kind, Kind::Face);
    app.lock_relation();
    app.click(ground(-0.7, -0.6));
    app.measure("0.3", ground(-0.5, -0.4));
    let round = app.doc.model.faces().find(|(_, f)| f.loops[0].len() == 24).unwrap().1;
    assert!(round.n.y.abs() > 1.0 - 1e-9);
}

#[test]
fn shapes_keep_the_plane_held_with_shift() {
    let mut app = cube();
    app.fit();
    app.keys_typed("r");
    app.shift(true, dvec3(1.1, 0., 0.9));
    let s = app.see(ground(-0.7, -0.6));
    assert_eq!(s.n, Some(-DVec3::Y));
    app.click(ground(-0.7, -0.6));
    app.shift(false, ground(-0.7, -0.6));
    app.measure("0.3;0.4", dvec3(-0.4, -0.6, 0.4));
    let area = |f: &crate::model::Face| (app.doc.model.area(f) - 0.12).abs() < 1e-9;
    let new = app.doc.model.faces().find(|(_, f)| area(f)).unwrap().1;
    assert!(new.n.y.abs() > 1.0 - 1e-9);
}

#[test]
fn references_work_inside_a_skewed_group() {
    let mut app = skewed();
    app.open_group(0);
    let f = app.frame();
    app.keys_typed("l");
    app.click(dvec3(0.7, 0.8, 2.));
    let from = app.tool().snapping().anchor.unwrap();
    app.rest_on(dvec3(2., 2., 2.));
    let s = app.see(dvec3(from.x, 1.97, 2.));
    assert_eq!(s.kind, Kind::Axis(1));
    close(s.p, dvec3(from.x, 2., 2.));
    // Square is square in the world, although the group is stretched unevenly.
    app.edit(|m| m.draw(&[(dvec3(1.2, 0.3, 2.), dvec3(1.7, 0.6, 2.))], false));
    let e = [dvec3(1.2, 0.3, 2.), dvec3(1.7, 0.6, 2.)].map(|p| f.world(p));
    app.refer(Thing::Edge(e));
    app.lock_relation();
    app.lock_relation();
    let s = app.see(dvec3(1.1, 1.2, 2.));
    let d = f.vector(s.p - from);
    assert!(d.length() > 0.05 && d.normalize().dot((e[1] - e[0]).normalize()).abs() < 1e-9);
}

#[test]
fn coordinates_can_be_typed() {
    let mut app = App::headless();
    app.keys_typed("l");
    app.click(ground(0.5, 0.5));
    let from = app.tool().snapping().anchor.unwrap();
    app.measure("<1;0,5;20cm>", ground(1., 1.));
    let end = from + dvec3(1., 0.5, 0.2);
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(end) < 1e-9));
    app.measure("[2,3,0]", ground(1.4, 1.));
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(ground(2., 3.)) < 1e-9));
    // The last one can still be corrected, as one step.
    app.measure("[2,1,0]", ground(2., 3.));
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(ground(2., 1.)) < 1e-9));
    assert!(!app.doc.model.verts().any(|(_, p)| p.y > 2.9));
    assert_eq!(app.undo.len(), 2);
    app.measure("6'", ground(1.4, 0.4));
    assert_eq!(app.undo.len(), 3);

    // In a group: along its axes, in world lengths.
    let mut app = skewed();
    app.open_group(0);
    app.keys_typed("l");
    app.click(dvec3(2., 2., 2.));
    app.measure("[-0.5,1,3]", dvec3(1., 1., 2.));
    let to = dvec3(-1., 1., 2.);
    assert!(app.doc.model.verts().any(|(_, p)| p.distance(to) < 1e-9));
}

// ---- entities ------------------------------------------------------------------------

#[test]
fn circles_and_cylinder_walls_are_picked_whole() {
    let mut app = round(0.0);
    let rim = ground(1.5, 1.);
    app.click(rim);
    assert_eq!(app.counts(), (0, 24, 0));
    app.click_with(rim, SHIFT);
    assert_eq!(app.counts(), (0, 0, 0));
    app.clicks(rim, 2);
    assert_eq!(app.counts(), (1, 24, 0));

    let mut app = round(1.0);
    let wall = dvec3(1., 0.5, 0.45);
    app.click(wall);
    assert_eq!(app.counts(), (24, 24, 0));
    app.clicks(wall, 2);
    assert_eq!(app.counts(), (24, 72, 0));
    app.clicks(wall, 3);
    assert_eq!(app.counts(), (26, 72, 0));
    // Deleting the wall leaves nothing invisible behind.
    app.click(wall);
    app.delete();
    let m = &app.doc.model;
    assert_eq!((m.faces().count(), m.edges().count()), (2, 48));

    // Move takes all of it, too.
    let mut app = round(0.0);
    app.keys_typed("m");
    let e = app.doc.model.edges().next().unwrap().1;
    let on = app.doc.model.v(e.a).lerp(app.doc.model.v(e.b), 0.25);
    app.click(on);
    app.lock_axis(0);
    app.hover(on + DVec3::X);
    app.measure("2", on + DVec3::X);
    let (lo, hi) = app.doc.model.bounds().unwrap();
    assert!((lo.x - 2.5).abs() < 1e-3 && (hi.x - lo.x - 1.0).abs() < 1e-6, "{lo} {hi}");
}

#[test]
fn modifiers_add_toggle_and_subtract() {
    let mut app = cube();
    app.keys_typed(" ");
    app.fit();
    let (top, front) = (dvec3(0.9, 1.2, 2.), dvec3(0.9, 0., 0.8));
    app.click(top);
    app.click_with(front, CTRL);
    app.click_with(front, CTRL);
    assert_eq!(app.counts(), (2, 0, 0));
    app.click_with(top, BOTH);
    app.click_with(top, BOTH);
    assert_eq!(app.counts(), (1, 0, 0));
    app.click_with(top, SHIFT);
    app.click_with(front, SHIFT);
    assert_eq!(app.selected_faces().len(), 1);
    app.invert_selection();
    assert_eq!(app.counts(), (5, 12, 0));
    app.select_none();
    assert!(app.sel.is_empty());
    // Modified clicks beside everything change nothing and do not leave a group.
    app.select_all();
    app.click_with(dvec3(-1.5, -1.5, 0.), CTRL);
    assert_eq!(app.counts(), (6, 12, 0));
}

#[test]
fn boxes_and_lassos_take_whole_entities() {
    let mut app = round(1.0);
    // Touching one edge of the rim from right to left takes the rim, the lid and the wall.
    let e = app.at(dvec3(1.5, 1., 1.0));
    let touch = Rect::from_center_size(e.pos, vec2(6.0, 6.0));
    select::region_select(&mut app, &touch, false, Pick::Replace);
    assert_eq!(app.counts().0, 25);
    select::region_select(&mut app, &touch, true, Pick::Replace);
    assert_eq!(app.counts(), (0, 0, 0));
    // A crossing box inside a face takes the face.
    let mut flat = App::headless();
    flat.click(DVec3::ZERO);
    flat.measure("2;2", ground(1., 1.));
    let c = flat.project(ground(0.9, 1.2)).unwrap();
    select::region_select(&mut flat, &Rect::from_center_size(c, vec2(4.0, 4.0)), false, Pick::Replace);
    assert_eq!(flat.counts(), (1, 0, 0));

    // Around everything, anticlockwise on screen, then half of it, clockwise.
    app.set_tool(&lasso::INFO);
    let r = Rect::from_center_size(app.rect.center(), app.rect.size() * 0.95);
    let mut draw = |pts: [Pos2; 4]| {
        for (i, pos) in pts.into_iter().chain([pts[0]]).enumerate() {
            let e = app.pointer(pos, Modifiers::NONE);
            if i == 0 { app.pointer_down(&e) } else { app.pointer_moved(&e) }
        }
        let e = Pointer { pos: pts[3], ..app.pointer(pts[3], Modifiers::NONE) };
        app.pointer_up(e, 1);
        app.settle();
        app.counts()
    };
    let around = [r.left_top(), r.left_bottom(), r.right_bottom(), r.right_top()];
    assert_eq!(draw(around), (26, 72, 0));
    let half = [r.center_top(), r.right_top(), r.right_bottom(), r.center_bottom()];
    assert_eq!(draw(half), (26, 72, 0));
    let mut back = half;
    back.reverse();
    assert_eq!(draw(back), (0, 0, 0));
}

// ---- eraser, hiding, softening ------------------------------------------------------------

#[test]
fn eraser_works_on_release_as_one_step() {
    let mut app = cube();
    app.fit();
    let n = app.undo.len();
    app.keys_typed("e");
    let (a, b) = (dvec3(0.6, 0., 2.), dvec3(2., 0., 1.2));
    let e = app.at(a);
    app.pointer_down(&e);
    let e = app.at(b);
    app.pointer_moved(&e);
    assert_eq!(app.doc.model.edges().count(), 12, "nothing happens before the release");
    app.cancel();
    app.pointer_up(e, 1);
    assert_eq!((app.doc.model.edges().count(), app.undo.len()), (12, n));
    app.stroke(&[a, b], Modifiers::NONE);
    assert_eq!((app.doc.model.edges().count(), app.undo.len()), (10, n + 1));
    app.step(true);
    assert_eq!(app.doc.model.edges().count(), 12);

    // Faces are never rubbed out.
    app.keys_typed("e");
    app.stroke(&[dvec3(0.9, 1.2, 2.)], Modifiers::NONE);
    assert_eq!((app.doc.model.faces().count(), app.undo.len()), (6, n));

    let mut app = round(1.0);
    app.keys_typed("e");
    app.click(dvec3(1.5, 1., 1.));
    assert_eq!(app.doc.model.edges().filter(|(_, e)| e.curve).count(), 24, "the whole rim goes");
}

#[test]
fn eraser_hides_and_softens() {
    let mut app = cube();
    app.fit();
    app.keys_typed("e");
    let n = app.undo.len();
    let edge = dvec3(0.6, 0., 2.);
    app.click_with(edge, SHIFT);
    assert_eq!((app.doc.model.last_hidden(), app.doc.model.edges().count()), (1, 12));
    assert!(app.edge_at(app.project(edge).unwrap()).is_none(), "not picked any more");
    app.click_with(dvec3(2., 0., 1.2), CTRL);
    assert_eq!(app.doc.model.edges().filter(|(_, e)| e.soft).count(), 1);
    assert_eq!(app.undo.len(), n + 2);
    near(app.world_volume(), 8.0);
    // The two faces are one now.
    app.keys_typed(" ");
    app.click(dvec3(1.9, 0., 0.6));
    assert_eq!(app.counts(), (2, 1, 0));
    app.step(true);
    app.step(true);
    assert!(app.doc.model.edges().all(|(_, e)| e.visible()));
    app.step(false);
    // Alt shows hidden geometry for the time being and brings back what it goes over.
    app.keys_typed("e");
    let e = app.at_with(edge, Modifiers::ALT);
    app.pointer_moved(&e);
    assert!(app.show_hidden);
    app.click_with(edge, Modifiers::ALT);
    assert!(app.doc.model.edges().all(|(_, e)| e.visible()));
    app.hover(edge);
    assert!(!app.show_hidden);
}

#[test]
fn hidden_geometry_is_out_of_the_way() {
    let mut app = cube();
    app.keys_typed(" ");
    app.fit();
    let top = dvec3(0.9, 1.2, 2.);
    app.click(top);
    let face = app.selected_faces()[0];
    app.hide_selected();
    assert!(app.sel.is_empty());
    app.settle();
    // The pointer goes through to the bottom.
    let below = app.face_at(app.project(top).unwrap()).unwrap();
    assert_ne!(below, face);
    app.click(dvec3(0.6, 0., 2.));
    app.click_with(dvec3(2., 0., 1.2), CTRL);
    app.click_with(dvec3(2., 0.7, 2.), CTRL);
    app.hide_selected();
    app.keys_typed("l");
    // All three edges at this corner are hidden, so there is nothing to snap to.
    assert_ne!(app.see(dvec3(2., 0., 2.)).kind, Kind::End);
    assert_eq!(app.see(dvec3(0., 0., 2.)).kind, Kind::End);
    app.select_all();
    assert_eq!(app.counts(), (5, 9, 0));

    app.set_show_hidden(true);
    app.keys_typed("l");
    assert_eq!(app.see(dvec3(2., 0., 2.)).kind, Kind::End);
    app.keys_typed(" ");
    app.click(top);
    assert_eq!(app.selected_faces(), [face]);
    app.unhide_selected();
    app.set_show_hidden(false);
    assert_eq!(app.selected_faces(), [face]);
    app.hide_selected();
    app.unhide_group(false);
    assert_eq!(app.counts(), (1, 0, 0));
    assert_eq!(app.doc.model.edges().filter(|(_, e)| e.hidden > 0).count(), 3);
    app.unhide_group(true);
    assert_eq!((app.counts(), app.doc.last_hidden()), ((0, 3, 0), 0));

    // Groups as well.
    app.select_all();
    app.make_group(false);
    app.hide_selected();
    app.settle();
    assert!(app.item_at(app.project(top).unwrap()).is_none());
    app.keys_typed("l");
    assert_eq!(app.see(dvec3(2., 0., 2.)).via.owner, None);
    app.unhide_group(true);
    assert_eq!(app.sole_inst(), Some(0));
}

#[test]
fn softening_a_selection() {
    let mut app = cube();
    app.select_all();
    assert!(app.can_soften(true) && !app.can_soften(false));
    app.soften_selected(true);
    app.settle();
    assert!(app.doc.model.edges().all(|(_, e)| e.soft));
    app.keys_typed(" ");
    app.fit();
    app.click(dvec3(0.9, 1.2, 2.));
    assert_eq!(app.counts(), (6, 12, 0));
    app.soften_selected(false);
    assert!(app.doc.model.edges().all(|(_, e)| !e.soft));
}

// ---- paint ---------------------------------------------------------------------------------

#[test]
fn paint_modes() {
    let (red, blue) = (Some([200, 0, 0].into()), Some([0, 0, 200].into()));
    let mut app = cube();
    // A second box that does not touch the first.
    app.edit(|m| m.append(&m.clone(), &DAffine3::from_translation(dvec3(3., 0., 0.))));
    app.fit();
    let count = |app: &App, c| app.doc.model.faces().filter(|(_, f)| f.color.front == c).count();
    app.color = red;
    app.keys_typed("b");
    let (top, front, other) = (dvec3(0.9, 1.2, 2.), dvec3(0.9, 0., 0.8), dvec3(3.9, 1.2, 2.));
    app.click(top);
    assert_eq!(count(&app, red), 1);
    app.color = blue;
    // Everything unpainted that can be reached without crossing the red top.
    app.click_with(front, CTRL);
    assert_eq!((count(&app, red), count(&app, blue), count(&app, None)), (1, 5, 6));
    app.click_with(top, Modifiers::ALT);
    assert_eq!(app.color, red);
    app.click_with(other, SHIFT);
    assert_eq!(count(&app, red), 7);
    app.color = blue;
    app.click_with(top, BOTH);
    assert_eq!((count(&app, red), count(&app, blue)), (6, 6));
    app.step(true);
    assert_eq!(count(&app, red), 7);

    // A closed group: its unpainted faces, for this copy only.
    let mut app = cube();
    app.edit(|m| m.paint(0, blue));
    app.select_all();
    app.make_group(true);
    app.edit_doc(|d| d.copy_insts(&HashSet::from([0]), &DAffine3::from_translation(dvec3(3., 0., 0.))));
    app.fit();
    app.color = red;
    app.keys_typed("b");
    app.sel.clear();
    app.click(top);
    assert_eq!((app.doc.insts[0].color, app.doc.insts[1].color, app.doc.depth()), (red, None, 0));
    let colours = |d: &Doc| {
        let mut v: Vec<_> = d.painted().iter().flat_map(|(m, _)| m.faces().map(|f| f.1.color.front).collect::<Vec<_>>()).collect();
        v.sort_by_key(|c| format!("{c:?}"));
        v
    };
    let seen = colours(&app.doc);
    assert_eq!(seen.iter().filter(|c| **c == red).count(), 5);
    assert_eq!(seen.iter().filter(|c| **c == blue).count(), 2);
    assert_eq!(colours(&Doc::from_json(&app.doc.to_json().unwrap()).unwrap()), seen);
    app.color = None;
    app.click_with(top, Modifiers::ALT);
    assert_eq!(app.color, red);
}

// ---- together with the transform tools -------------------------------------------------------

#[test]
fn rotating_about_a_hovered_edge() {
    let mut app = cube();
    app.fit();
    app.line(&[dvec3(0.4, 0.5, 2.), dvec3(1.4, 1.1, 2.)]);
    let u = dvec3(1.0, 0.6, 0.).normalize();
    app.select_all();
    app.make_group(false);
    app.select_all();
    app.keys_typed("q");
    app.rest_on(dvec3(0.4, 0.5, 2.) + u * 0.4);
    app.lock_relation();
    let c = dvec3(2., 0., 2.);
    app.click(c);
    app.click(c + u.cross(DVec3::Z) * 0.6);
    assert_eq!(app.infer.down(), None);
    app.measure("90", c + DVec3::Z * 0.5);
    let xf = app.doc.insts[0].xf;
    // The centre and the axis stay, everything else has turned.
    close(xf.transform_vector3(u), u);
    close(xf.transform_point3(c), c);
    near(xf.transform_vector3(DVec3::Z).z, 0.0);
}

#[test]
fn rotate_keeps_its_plane_with_shift() {
    let mut app = cube();
    app.fit();
    app.select_all();
    app.keys_typed("q");
    let side = dvec3(1.2, 0., 0.7);
    app.hover(side);
    app.shift(true, side);
    let c = dvec3(0., 0., 2.);
    app.click_with(c, SHIFT);
    app.shift(false, c);
    app.click(dvec3(1., 0., 2.));
    app.measure("90", dvec3(0.3, 0., 1.5));
    // Turned about Y, so the box keeps its width along it.
    let (lo, hi) = app.doc.model.bounds().unwrap();
    near(lo.y, 0.);
    near(hi.y, 2.);
    near((hi.x - 0.).max(-lo.x), 2.);
    near(app.world_volume(), 8.);
}

#[test]
fn transform_tools_take_whole_surfaces() {
    let mut app = round(1.0);
    let wall = dvec3(1., 0.5, 0.45);
    app.sel.clear();
    app.keys_typed("s");
    app.click(wall);
    assert_eq!(app.counts(), (24, 24, 0));
    app.sel.clear();
    app.keys_typed("m");
    app.click(wall);
    app.lock_axis(0);
    app.hover(wall + DVec3::X);
    app.measure("<2;0;1'>", wall + DVec3::X);
    // The lids share all corners of the wall and come along.
    let (lo, hi) = app.doc.model.bounds().unwrap();
    assert!((lo - dvec3(2.5, 0.5, 0.3048)).length() < 1e-2 && (hi.z - 1.3048).abs() < 1e-9, "{lo} {hi}");
    assert!(app.doc.model.volume().is_some());
}

#[test]
fn offset_curves_stay_separate_curves() {
    // Two arcs with a corner between them, like a leaf.
    let mut app = App::headless();
    let arc = |from: f64, c: DVec3| -> Vec<DVec3> {
        (0..=8).map(|i| (from + i as f64 / 8.0 * std::f64::consts::FRAC_PI_2).sin_cos()).map(|(s, k)| c + dvec3(k, s, 0.)).collect()
    };
    let half = std::f64::consts::FRAC_PI_2;
    let (a, b) = (arc(0., DVec3::ZERO), arc(2. * half, dvec3(1., 1., 0.)));
    for l in [&a, &b] {
        let segs: Vec<_> = l.windows(2).map(|w| (w[0], w[1])).collect();
        app.edit(|m| m.draw(&segs, true));
    }
    app.fit();
    let groups = |app: &App| app.doc.model.edges().map(|(_, e)| e.group).collect::<HashSet<_>>();
    assert_eq!((app.doc.model.faces().count(), groups(&app).len()), (1, 2));
    app.keys_typed("f");
    let middle = dvec3(0.5, 0.5, 0.);
    app.click(middle);
    app.measure("0.1", middle + dvec3(0.02, 0.01, 0.));
    assert_eq!(app.doc.model.faces().count(), 2);
    let g = groups(&app);
    assert!(g.len() == 4 && !g.contains(&0), "{g:?}");

    // A circle's offset is one circle, wherever its outline starts.
    let mut app = round(0.0);
    app.sel.clear();
    app.keys_typed("f");
    app.click(ground(1., 1.));
    app.measure("0.1", ground(1.1, 1.));
    assert_eq!((app.doc.model.edges().count(), groups(&app).len()), (48, 2));
}

#[test]
fn guides_do_not_drag_shapes_away_from_the_pointer() {
    let mut app = cube();
    app.fit();
    app.keys_typed("r");
    let corner = dvec3(0., 0., 2.);
    assert_eq!(app.rest_on(corner).kind, Kind::End);
    app.click(ground(-1.0, -0.8));
    // Beside the line down from the corner, but far from its foot on the ground.
    let e = app.at(dvec3(-0.02, 0., 1.2));
    let pl = Plane::new(DVec3::ZERO, DVec3::Z);
    let (p, free) = (app.onto(&e, &pl).unwrap(), app.on_plane(e.pos, &pl).unwrap());
    close(p, free);
    // In line with a corner in the same plane it does count.
    assert_eq!(app.rest_on(DVec3::ZERO).kind, Kind::End);
    let e = app.at(ground(-0.01, -0.5));
    assert!(matches!(e.snap.kind, Kind::From(_)));
    near(app.onto(&e, &pl).unwrap().x, 0.0);
}

/// A quarter of a circle of radius 2 around (1, 1), from (3, 1) to (1, 3), in `segs` parts.
fn quarter(segs: usize) -> App {
    let mut app = App::headless();
    let at = |i: usize| {
        let a = i as f64 / segs as f64 * std::f64::consts::FRAC_PI_2;
        ground(1. + 2. * a.cos(), 1. + 2. * a.sin())
    };
    let line: Vec<_> = (0..segs).map(|i| (at(i), at(i + 1))).collect();
    app.edit(|m| m.draw(&line, true));
    app.keys_typed("l");
    app.fit();
    app
}

#[test]
fn an_arc_has_a_middle_of_its_own() {
    let d = std::f64::consts::SQRT_2;
    for segs in [6, 7] {
        let mut app = quarter(segs);
        // With an odd number that is the middle of a segment, inside the true circle.
        let r = if segs == 6 { 2.0 } else { 2.0 * (std::f64::consts::FRAC_PI_2 / 14.0).cos() };
        let middle = ground(1. + r / d, 1. + r / d);
        let s = app.see(middle);
        assert_eq!(s.kind, Kind::ArcMid, "{segs}");
        close(s.p, middle);
        // Further along there are plain corners, and the ends stay ends.
        assert_eq!(app.see(ground(3., 1.)).kind, Kind::End);
        let a = std::f64::consts::FRAC_PI_2 / segs as f64;
        assert_eq!(app.see(ground(1. + 2. * a.cos(), 1. + 2. * a.sin())).kind, Kind::End);
        // Also in a closed group.
        app.select_all();
        app.make_group(false);
        app.keys_typed("l");
        let s = app.see(middle);
        assert_eq!((s.kind, s.via.owner), (Kind::ArcMid, Some(Item::Inst(0))));
    }
    // A whole circle has none.
    let mut app = round(0.0);
    app.keys_typed("l");
    let corners: Vec<DVec3> = app.doc.model.verts().map(|v| v.1).collect();
    assert!(corners.iter().all(|c| app.see(*c).kind == Kind::End));
}

#[test]
fn lines_touch_curves() {
    // Going on from the end of an arc.
    let mut app = quarter(8);
    app.click(ground(1., 3.));
    let s = app.see(ground(-0.5, 3.003));
    assert_eq!(s.kind, Kind::Axis(0), "an axis comes first where it is the tangent, too");
    app.cancel();
    let a = std::f64::consts::FRAC_PI_8;
    let (sin, cos) = a.sin_cos();
    let corner = ground(1. + 2. * cos, 1. + 2. * sin);
    app.click(corner);
    let s = app.see(corner + ground(sin, -cos) * 1.3);
    assert_eq!(s.kind, Kind::Along(Rel::Tangent));
    assert!((s.p - corner).normalize().cross(ground(sin, -cos)).length() < 1e-9);

    // From outside to a circle that was hovered: past the last corner without cutting in.
    let mut app = round(0.0);
    app.keys_typed("l");
    let rim: Vec<DVec3> = app.doc.model.verts().map(|v| v.1).collect();
    app.rest_on(rim[3]);
    let from = ground(2.5, 0.2);
    app.click(from);
    let touching = app.tangents(from);
    assert_eq!(touching.len(), 2);
    for (rail, at) in touching {
        let d = (at - from).normalize();
        let side: Vec<f64> = rim.iter().map(|p| d.cross(*p - from).z).collect();
        assert!(side.iter().all(|s| *s > -1e-9) || side.iter().all(|s| *s < 1e-9));
        // Close to the real tangent, and there is a corner.
        assert!((d.dot((at - ground(1., 1.)).normalize())).abs() < 0.14);
        let s = app.see(at);
        assert_eq!((s.kind, s.via.rim), (Kind::End, Some(0)));
        let s = app.see(rail.at(1.4));
        assert_eq!(s.kind, Kind::Along(Rel::Tangent));
    }
    // From inside, or from above, there is none.
    assert!(app.tangents(ground(1.1, 1.)).is_empty() && app.tangents(dvec3(2.5, 0.2, 1.)).is_empty());
}

#[test]
fn polygons_show_their_centre_but_no_tangents() {
    let mut app = App::headless();
    app.set_tool(TOOLS.iter().copied().flatten().find(|t| t.en == "Polygon").unwrap());
    app.click(ground(1., 1.));
    app.measure("0.5", ground(1.5, 1.));
    app.keys_typed("l");
    app.fit();
    app.rest_on(ground(1.5, 1.));
    assert_eq!(app.see(ground(1.001, 1.)).kind, Kind::Center);
    assert!(app.tangents(ground(2.5, 0.2)).is_empty());
}

#[test]
fn hovered_edges_go_on() {
    let mut app = App::headless();
    app.line(&[ground(0., 0.), ground(1., 0.5)]);
    app.line(&[ground(0., 2.), ground(1., 1.7)]);
    app.keys_typed("l");
    app.fit();
    // From the end of an edge, without having been on the edge.
    app.rest_on(ground(1., 0.5));
    let s = app.see(ground(1.6, 0.8));
    assert_eq!(s.kind, Kind::Along(Rel::Extension));
    assert!(s.p.distance(ground(1.6, 0.8)) < 1e-6);
    // Not along the edge itself.
    assert_eq!(app.see(ground(0.4, 0.2)).kind, Kind::Edge);
    // Where two of them would meet.
    app.rest_on(ground(1., 1.7));
    let x = 2.0 / 0.8;
    let s = app.see(ground(x, x * 0.5));
    close(s.p, ground(x, x * 0.5));
    // And where a line along an axis meets one.
    app.click(ground(2., 0.2));
    let s = app.see(ground(2., 1.0));
    assert_eq!(s.kind, Kind::Axis(1));
    assert!(s.p.distance(ground(2., 1.)) < 1e-6);
    assert!(s.via.from.iter().flatten().any(|f| f.1 == crate::app::infer::ALONG));
}
