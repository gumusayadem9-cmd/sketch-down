//! What the context menu offers for edges, faces and groups besides what the tools do.

use super::App;
use super::commands::{Command, Entry, Entry::Cmd, Menu, command, toggle};
use super::selection::{Parts, Pick};
use super::tools::divide::{self, Divide};
use crate::geom::EPS;
use crate::material::Paint;
use crate::render::Item;
use glam::{DAffine3, DMat3, DVec3};
use std::collections::HashSet;

command!(BORDERS, "Sınır kenarları", "Bounding edges", &[], has_face, |a, _| a.select_borders());
command!(NEXT_TO, "Komşu yüzeyler", "Connected faces", &[], has_loose, |a, _| a.select_next_to());
command!(SAME_TAG, "Aynı etiketliler", "All on same tag", &[], |a| matches!(a.tag_selected(), Some(Some(_))), |a, _| {
    if let Some(Some(t)) = a.tag_selected() {
        a.select_tagged(t);
    }
});
command!(SAME_PAINT, "Aynı malzemeliler", "All with same material", &[], has_painted, |a, _| a.select_same_paint());
command!(NO_EDGES, "Kenarları çıkar", "Deselect edges", &[], has_edge, |a, _| {
    a.sel.retain(|i| !matches!(i, Item::Edge(_)));
    a.stale = true;
});

command!(DIVIDE, "Kenarı böl…", "Divide…", &[], |a| sole_edge(a).is_some(), |a, _| {
    if let Some(e) = sole_edge(a) {
        a.start_tool(&divide::INFO, Box::new(Divide::of(e)));
    }
});
command!(EXPLODE_CURVE, "Eğriyi parçala", "Explode curve", &[], |a| edges(a).iter().any(|e| a.doc.model.edge(*e).is_some_and(|e| e.group > 0)), |a, _| {
    let e = edges(a);
    a.edit(|m| m.explode_curves(&e));
});
command!(WELD, "Kenarları kaynat", "Weld edges", &[], |a| edges(a).len() > 1 && !a.one_curve(), |a, _| a.weld());
command!(ORIENT, "Yüzeyleri yönlendir", "Orient faces", &[], has_face, |a, _| a.orient_faces());
command!(FACE_IT, "Görünümü hizala", "Align view", &[], |a| sole_face(a).is_some(), |a, _| {
    if let Some(f) = sole_face(a).and_then(|f| a.doc.model.face(f)) {
        a.look_onto(a.frame().normal(f.n));
    }
});

command!(FLIP_X, "Kırmızı eksende", "Red axis", &[], unlocked_inst, |a, _| a.flip_along(0));
command!(FLIP_Y, "Yeşil eksende", "Green axis", &[], unlocked_inst, |a, _| a.flip_along(1));
command!(FLIP_Z, "Mavi eksende", "Blue axis", &[], unlocked_inst, |a, _| a.flip_along(2));
command!(RESET_SCALE, "Ölçeği sıfırla", "Reset scale", &[], |a| a.straightened(unscaled).is_some(), |a, _| a.straighten(unscaled));
command!(RESET_SKEW, "Eğikliği sıfırla", "Reset skew", &[], |a| a.straightened(unskewed).is_some(), |a, _| a.straighten(unskewed));

toggle!(HIDE_REST, "Düzenlerken dışını gizle", "Hide rest of model", &[], |a| a.hide_rest, |a, _| {
    a.hide_rest = !a.hide_rest;
    a.stale = true;
    a.stale_rest = true;
});

pub static SELECT: Menu = Menu {
    tr: "Seç",
    en: "Select",
    entries: &[
        Cmd(&BORDERS), Cmd(&NEXT_TO), Cmd(&super::commands::CONNECTED), Cmd(&SAME_TAG), Cmd(&SAME_PAINT), Entry::Line,
        Cmd(&NO_EDGES), Cmd(&super::commands::INVERT),
    ],
};
pub static FLIP: Menu = Menu { tr: "Aynala", en: "Flip along", entries: &[Cmd(&FLIP_X), Cmd(&FLIP_Y), Cmd(&FLIP_Z)] };
/// Shown only where they make sense.
pub static PARTICULAR: &[&Command] = &[&FACE_IT, &DIVIDE, &EXPLODE_CURVE, &WELD, &RESET_SCALE, &RESET_SKEW];

fn edges(a: &App) -> HashSet<u32> {
    Parts::of(&a.sel).edges
}
fn has_edge(a: &App) -> bool {
    a.sel.iter().any(|i| matches!(i, Item::Edge(_)))
}
fn has_face(a: &App) -> bool {
    a.sel.iter().any(|i| matches!(i, Item::Face(_)))
}
fn has_loose(a: &App) -> bool {
    has_edge(a) || has_face(a)
}
fn sole_edge(a: &App) -> Option<u32> {
    let mut s = a.sel.iter();
    let (Some(Item::Edge(e)), None) = (s.next(), s.next()) else { return None };
    a.doc.model.edge(*e).filter(|e| e.group == 0).map(|_| *e)
}
fn sole_face(a: &App) -> Option<u32> {
    let mut s = a.sel.iter();
    let (Some(Item::Face(f)), None) = (s.next(), s.next()) else { return None };
    Some(*f)
}
fn has_painted(a: &App) -> bool {
    a.sel.iter().any(|i| match *i {
        Item::Face(f) => a.doc.model.face(f).is_some_and(|f| f.color.any().next().is_some()),
        Item::Inst(i) => a.doc.insts.get(i as usize).is_some_and(|i| i.color.is_some()),
        _ => false,
    })
}
fn unlocked_inst(a: &App) -> bool {
    a.sole_inst().and_then(|i| a.doc.insts.get(i as usize)).is_some_and(|i| !i.locked)
}

fn with_columns(m: DMat3, f: impl Fn(usize) -> DVec3) -> DMat3 {
    let new = DMat3::from_cols(f(0), f(1), f(2));
    if new.is_finite() && new.determinant().abs() > 1e-12 { new } else { m }
}
/// The same directions, each as long as it was drawn.
fn unscaled(m: DMat3) -> DMat3 {
    with_columns(m, |i| m.col(i).normalize_or_zero())
}
/// The same lengths, at right angles to each other. The first direction stays, and the second
/// as well as it can.
fn unskewed(m: DMat3) -> DMat3 {
    let x = m.x_axis.normalize_or_zero();
    let y = m.y_axis.reject_from_normalized(x).normalize_or_zero();
    let z = x.cross(y) * m.determinant().signum();
    with_columns(m, |i| [x, y, z][i] * m.col(i).length())
}

impl App {
    /// The edges around what is selected, and not those inside it.
    fn select_borders(&mut self) {
        let faces = Parts::of(&self.sel).faces;
        let at = self.doc.model.edge_faces();
        let border = |e: &u32| at[e].iter().filter(|f| faces.contains(f)).count() == 1 || at[e].len() == 1;
        let all: HashSet<u32> = faces.iter().flat_map(|f| self.doc.model.edges_of_face(*f)).collect();
        self.pick(all.into_iter().filter(border).map(Item::Edge).collect(), Pick::Add);
    }
    /// The faces that have an edge in common with what is selected.
    fn select_next_to(&mut self) {
        let (p, m) = (Parts::of(&self.sel), &self.doc.model);
        let at = m.edge_faces();
        let edges = p.faces.iter().flat_map(|f| m.edges_of_face(*f)).chain(p.edges);
        let mut faces: HashSet<u32> = edges.filter_map(|e| at.get(&e)).flatten().copied().collect();
        faces.retain(|f| m.face(*f).is_some_and(|f| self.sees_face(f)));
        self.pick(faces.into_iter().map(Item::Face).collect(), Pick::Add);
    }
    fn select_same_paint(&mut self) {
        let d = &self.doc;
        let of = |i: &Item| -> Vec<Paint> {
            match *i {
                Item::Face(f) => d.model.face(f).into_iter().flat_map(|f| f.color.any()).map(Paint::bare).collect(),
                Item::Inst(i) => d.insts.get(i as usize).and_then(|x| x.color).map(Paint::bare).into_iter().collect(),
                _ => vec![],
            }
        };
        let wanted: Vec<Paint> = self.sel.iter().flat_map(of).collect();
        let mut all = self.everything();
        all.retain(|i| of(i).iter().any(|c| wanted.contains(c)));
        self.pick(all, Pick::Add);
    }
    /// Whether the selected edges are one curve already.
    fn one_curve(&self) -> bool {
        let e = edges(self);
        let first = e.iter().next().and_then(|e| self.doc.model.edge(*e)).filter(|e| e.curve).map(|e| e.group);
        first.is_some_and(|g| e.iter().all(|e| self.doc.model.edge(*e).is_some_and(|e| e.group == g)))
    }
    fn weld(&mut self) {
        self.cancel();
        let (e, before) = (edges(self), self.doc.clone());
        match self.doc.model.weld(&e) {
            0 => self.note = self.t("Bu kenarlar uç uca değil", "These edges do not run on from each other").into(),
            _ => self.commit(before),
        }
    }
    /// Turns what is connected to the selected faces to show the same side.
    fn orient_faces(&mut self) {
        self.cancel();
        let mut faces: Vec<u32> = Parts::of(&self.sel).faces.into_iter().collect();
        faces.sort_unstable();
        let before = self.doc.clone();
        if self.doc.model.orient(faces[0]) > 0 {
            self.commit(before);
        } else {
            self.note = self.t("Bağlı yüzeylerin hepsi aynı yöne bakıyor", "All connected faces look the same way already").into();
        }
    }
    /// Looks straight onto a plane from where a normal, in the world, points to.
    pub fn look_onto(&mut self, n: DVec3) {
        let d = -n;
        // Straight up or down the present heading is as good as any.
        let yaw = if d.x.hypot(d.y) > 1e-6 { d.y.atan2(d.x) } else { self.camera.yaw };
        self.view(yaw, d.z.clamp(-1.0, 1.0).asin());
    }
    /// Mirrors the selected group where it is, along one of its own axes.
    fn flip_along(&mut self, axis: usize) {
        self.cancel();
        let Some(i) = self.sole_inst().map(|i| i as usize) else { return };
        let Some((lo, hi)) = self.doc.own_bounds(i) else { return };
        let (mid, mut s) = (DAffine3::from_translation((lo + hi) * 0.5), DVec3::ONE);
        s[axis] = -1.0;
        let flip = mid * DAffine3::from_scale(s) * mid.inverse();
        self.edit_doc(|d| d.insts[i].xf *= flip);
    }
    /// The selected group with its directions put in order, if that makes a difference.
    fn straightened(&self, by: fn(DMat3) -> DMat3) -> Option<DMat3> {
        let x = self.sole_inst().and_then(|i| self.doc.insts.get(i as usize)).filter(|x| !x.locked)?;
        let m = by(x.xf.matrix3);
        (!m.abs_diff_eq(x.xf.matrix3, EPS)).then_some(m)
    }
    fn straighten(&mut self, by: fn(DMat3) -> DMat3) {
        self.cancel();
        if let Some((i, m)) = self.sole_inst().zip(self.straightened(by)) {
            self.edit_doc(|d| d.insts[i as usize].xf.matrix3 = m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;
    use glam::{DQuat, dvec3};

    /// A box 3 × 2 × 1 with its top painted.
    fn block() -> App {
        let mut app = App::headless();
        let p = [(0., 0.), (3., 0.), (3., 2.), (0., 2.)].map(|(x, y)| dvec3(x, y, 0.));
        app.edit(|m| {
            m.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
            let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
            m.push_pull(f, n).unwrap();
            let top = m.faces().find(|(_, f)| m.v(f.loops[0][0]).z > 0.5 && f.n.z.abs() > 0.5).unwrap().0;
            m.paint(top, Some([200, 30, 30].into()));
        });
        app
    }
    fn top(app: &App) -> u32 {
        app.doc.model.faces().find(|f| f.1.color.any().next().is_some()).unwrap().0
    }
    fn run(app: &mut App, c: &Command) {
        assert!((c.enabled)(app), "{}", c.en);
        (c.run)(app, &Context::default());
    }
    fn count(app: &App) -> (usize, usize, usize) {
        let p = Parts::of(&app.sel);
        (p.faces.len(), p.edges.len(), p.insts.len())
    }

    #[test]
    fn selecting_from_what_is_selected() {
        let mut app = block();
        app.sel = HashSet::from([Item::Face(top(&app))]);
        run(&mut app, &BORDERS);
        assert_eq!(count(&app), (1, 4, 0));
        run(&mut app, &NEXT_TO);
        assert_eq!(count(&app), (5, 4, 0));
        // Two faces side by side have a border around both.
        run(&mut app, &NO_EDGES);
        run(&mut app, &BORDERS);
        assert_eq!(count(&app), (5, 4, 0), "only the rim of the bottom is not inside");
        assert!(!(NO_EDGES.enabled)(&app) || count(&app).1 > 0);
        // A group in the same colour, and a second one in another.
        app.sel = app.everything();
        app.make_group(false);
        app.edit_doc(|d| {
            d.insts[0].color = Some([200, 30, 30].into());
            let mut i = d.insts[0];
            i.xf = DAffine3::from_translation(dvec3(5., 0., 0.));
            d.insts.push(i);
            i.color = Some([1, 2, 3].into());
            d.insts.push(i);
        });
        app.sel = HashSet::from([Item::Inst(1)]);
        run(&mut app, &SAME_PAINT);
        assert_eq!(app.sel, HashSet::from([Item::Inst(0), Item::Inst(1)]));
    }

    #[test]
    fn dividing_an_edge() {
        let mut app = block();
        app.fit();
        let m = &app.doc.model;
        let e = m.edges().find(|(_, e)| (m.v(e.a) - m.v(e.b)).x.abs() > 2.9 && m.v(e.a).z > 0.5).unwrap().0;
        let ends = m.edge(e).map(|e| [m.v(e.a), m.v(e.b)]).unwrap();
        app.sel = HashSet::from([Item::Edge(e)]);
        run(&mut app, &DIVIDE);
        assert!(app.tool().busy());
        // A quarter of the way along stands for four parts.
        let steps = app.undo.len();
        app.click(ends[0].lerp(ends[1], 0.25));
        assert_eq!((app.doc.model.edges().count(), app.undo.len()), (12 + 3, steps + 1));
        assert!(app.retype("6"));
        assert!(!app.retype("1") && !app.retype("1000") && !app.retype("x"));
        assert_eq!((app.doc.model.edges().count(), app.undo.len()), (12 + 5, steps + 1));
        assert!((app.doc.model.volume().unwrap() - 6.).abs() < 1e-9);
    }

    #[test]
    fn curves_from_edges_and_back() {
        let mut app = block();
        let t = top(&app);
        app.sel = app.doc.model.edges_of_face(t).into_iter().take(2).map(Item::Edge).collect();
        let n = app.undo.len();
        if !(WELD.enabled)(&app) {
            panic!("two edges can be welded");
        }
        (WELD.run)(&mut app, &Context::default());
        let one = *Parts::of(&app.sel).edges.iter().next().unwrap();
        assert_eq!((app.doc.model.curve_of(one).len(), app.undo.len()), (2, n + 1));
        assert!(!(WELD.enabled)(&app));
        run(&mut app, &EXPLODE_CURVE);
        assert_eq!(app.doc.model.curve_of(one).len(), 1);
        assert!(!(EXPLODE_CURVE.enabled)(&app));
    }

    #[test]
    fn groups_are_straightened_and_mirrored() {
        let mut app = block();
        app.sel = app.everything();
        app.make_group(false);
        let turn = DMat3::from_quat(DQuat::from_rotation_z(0.4));
        let skew = DMat3::from_cols(DVec3::X, dvec3(0.5, 1.0, 0.0), DVec3::Z);
        app.edit_doc(|d| d.insts[0].xf = DAffine3 { matrix3: turn * skew * DMat3::from_diagonal(dvec3(2., 1., 3.)), translation: dvec3(7., 0., 0.) });
        run(&mut app, &RESET_SKEW);
        let m = app.doc.insts[0].xf.matrix3;
        assert!(m.x_axis.dot(m.y_axis).abs() < 1e-9 && (m.y_axis.length() - 1.25_f64.sqrt()).abs() < 1e-9);
        assert!(!(RESET_SKEW.enabled)(&app));
        run(&mut app, &RESET_SCALE);
        let x = app.doc.insts[0].xf;
        assert!(x.matrix3.abs_diff_eq(turn, 1e-9) && x.translation == dvec3(7., 0., 0.));
        assert!(!(RESET_SCALE.enabled)(&app));
        // Mirrored it stays in its place.
        let box_before = app.doc.inst_bounds(0).unwrap();
        run(&mut app, &FLIP_Y);
        let b = app.doc.inst_bounds(0).unwrap();
        assert!(app.doc.insts[0].xf.matrix3.determinant() < 0.0);
        assert!(b.0.distance(box_before.0) < 1e-9 && b.1.distance(box_before.1) < 1e-9);
        assert!(app.doc.inst_volume(0).unwrap() > 0.0);
    }

    #[test]
    fn the_rest_can_be_hidden_while_editing() {
        let mut app = block();
        app.sel = app.everything();
        app.make_group(false);
        app.edit_doc(|d| {
            let mut i = d.insts[0];
            i.xf = DAffine3::from_translation(dvec3(5., 0., 0.));
            d.insts.push(i);
        });
        app.fit();
        app.open_group(0);
        assert!(!app.rest.pick.is_empty());
        run(&mut app, &HIDE_REST);
        app.rebuild();
        assert!(app.rest.pick.is_empty() && !app.scene.pick.is_empty());
        app.exit_group();
        assert!(!app.rest.pick.is_empty());
    }
}
