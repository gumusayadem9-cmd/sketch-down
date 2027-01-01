//! Moving, copying and arrays; also puts down component instances and pasted things.

use super::entry::Array;
use super::rotate::Turn;
use super::{Pointer, Tool, ToolInfo};
use crate::app::cage::Cage;
use crate::app::grab::Grab;
use crate::app::snap::{AXES, AXIS_COLORS, Kind, Snapping};
use crate::app::{App, PREVIEW};
use crate::doc::{Clip, Inst};
use crate::fold;
use crate::geom::Plane;
use crate::render::Item;
use eframe::egui::{Color32, Key, Painter, Pos2, Stroke, vec2};
use glam::{DAffine3, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Taşı",
    en: "Move",
    key: Some(Key::M),
    icon: |i| {
        i.line(&[(12., 3.), (12., 21.)]);
        i.line(&[(3., 12.), (21., 12.)]);
        i.accent(&[(9.5, 5.5), (12., 3.), (14.5, 5.5)]);
        i.accent(&[(9.5, 18.5), (12., 21.), (14.5, 18.5)]);
        i.accent(&[(5.5, 9.5), (3., 12.), (5.5, 14.5)]);
        i.accent(&[(18.5, 9.5), (21., 12.), (18.5, 14.5)]);
    },
    make: || Box::new(Move::default()),
};

#[derive(Default)]
pub struct Move {
    state: State,
    last: Option<Last>,
    copy: Copying,
    /// Bend faces even where the move could be kept from doing so.
    fold: bool,
    grips: Grips,
    /// The instance pointed at last; its grips stay while the pointer is around its box.
    near: Option<u32>,
}

/// What was done last, for typing another value.
enum Last {
    Move(Moved),
    Turn(Turn),
}

struct Moved {
    grab: Box<Grab>,
    from: DVec3,
    by: DVec3,
    array: Option<Array>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Copying {
    #[default]
    No,
    Once,
    /// Every click puts down another copy.
    Stamp,
}

/// Which points of an instance's box can be grabbed: how many of the three
/// coordinates are in the middle.
#[derive(Clone, Copy, Default, PartialEq)]
struct Grips(u32);

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Drag {
        from: DVec3,
        grab: Box<Grab>,
        /// Directions, in the world, in which moving would bend faces.
        limits: Vec<DVec3>,
    },
    Turn(Turn),
    /// Something new waiting to be put down.
    Place {
        what: Thing,
        /// Its edges relative to where it is held.
        ghost: Vec<(DVec3, DVec3)>,
    },
}

enum Thing {
    /// Another instance of a component.
    Def(usize),
    /// Pasted things, held at this point of theirs.
    Clip(Arc<Clip>, DVec3),
}

impl Move {
    pub fn placing(def: usize, ghost: Vec<(DVec3, DVec3)>) -> Self {
        Self { state: State::Place { what: Thing::Def(def), ghost }, ..Default::default() }
    }
    pub fn pasting(clip: Arc<Clip>, hold: DVec3, ghost: Vec<(DVec3, DVec3)>) -> Self {
        Self { state: State::Place { what: Thing::Clip(clip, hold), ghost }, ..Default::default() }
    }
    fn start(&mut self, app: &mut App, mut grab: Grab, from: DVec3) {
        if self.copy != Copying::No {
            grab.toggle_copy(app);
        }
        let f = app.frame();
        let limits: Vec<DVec3> = grab.limits().into_iter().map(|n| f.normal(n)).collect();
        self.state = State::Drag { from, grab: Box::new(grab), limits: fold::span(&limits) };
    }
    fn finish(&mut self, app: &mut App, mut grab: Box<Grab>, from: DVec3, array: Option<Array>) {
        let by = grab.xf().translation;
        let done = if grab.copying() && by.length() > 1e-6 {
            grab.place(app, &places(by, array))
        } else {
            grab.finish(app)
        };
        self.last = done.then_some(Last::Move(Moved { grab, from, by, array }));
        self.copy = Copying::No;
    }
    /// The instance whose box offers grips, with that box.
    fn boxed(&self, app: &App) -> Option<(HashSet<Item>, Cage)> {
        let i = if app.sel.is_empty() { self.near } else { app.sole_inst() }?;
        let items = HashSet::from([Item::Inst(i)]);
        Cage::of(app, &items, false).map(|c| (items, c))
    }
    fn grip_points(&self, cage: &Cage) -> Vec<DVec3> {
        let mut g = cage.grips();
        let flat = (0..3).filter(|&i| cage.flat.test(i)).count() as u32;
        g.retain(|g| (0..3).filter(|&i| g[i] == 0.0).count() as u32 == (self.grips.0 + flat).min(3));
        g
    }
    fn grip(&self, app: &App, cage: &Cage, pos: Pos2) -> Option<DVec3> {
        let near = |g: DVec3| Some((app.project(cage.at(g))?.distance(pos), cage.at(g)));
        let hits = self.grip_points(cage).into_iter().filter_map(near).filter(|x| x.0 < 10.0);
        hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }
}

/// The four handles on the side of the box under the pointer: its middle, and theirs.
fn handles(app: &App, cage: &Cage, pos: Pos2) -> Option<(DVec3, DVec3, [DVec3; 4])> {
    if app.lock.is_some() {
        return None;
    }
    let g = cage.side(app, &app.ray(pos))?;
    let i = (0..3).find(|&i| g[i] != 0.0)?;
    let (u, v) = (AXES[(i + 1) % 3] * 0.6, AXES[(i + 2) % 3] * 0.6);
    let at = [u, v, -u, -v].map(|w| cage.at(g + w));
    let f = app.frame();
    let axis = f.vector(at[0] - at[2]).cross(f.vector(at[1] - at[3])).try_normalize()?;
    // Too small to be told apart from the grips.
    let apart = app.project(at[0])?.distance(app.project(at[2])?).min(app.project(at[1])?.distance(app.project(at[3])?));
    (apart > 30.0).then(|| (cage.at(g), axis, at))
}
fn handle_at(app: &App, cage: &Cage, pos: Pos2) -> Option<(DVec3, DVec3, DVec3)> {
    let (c, axis, at) = handles(app, cage, pos)?;
    at.into_iter().find(|p| app.project(*p).is_some_and(|q| q.distance(pos) < 9.0)).map(|p| (c, axis, p))
}

fn places(by: DVec3, array: Option<Array>) -> Vec<DAffine3> {
    Array::steps(array).into_iter().map(|t| DAffine3::from_translation(by * t)).collect()
}

/// Where the pointer pulls to when only some directions keep the faces flat.
fn within(app: &App, e: &Pointer, from: DVec3, limits: &[DVec3]) -> DVec3 {
    let f = app.frame();
    let w = f.world(from);
    let to_ray = || {
        let ray = app.ray(e.pos);
        match limits {
            [n] => ray.plane(&Plane::new(w, *n)).filter(|t| *t > 0.0 && *t < app.camera.farthest()).map(|t| ray.at(t)),
            [n, m] => {
                let d = n.cross(*m).normalize();
                ray.closest_on_line(w, d).map(|s| w + d * s)
            }
            _ => None,
        }
    };
    let loose = matches!(e.snap.kind, Kind::Free | Kind::Face);
    let to = Some(()).filter(|_| loose).and_then(|()| to_ray()).unwrap_or(f.world(e.snap.p));
    let d = limits.iter().fold(to - w, |d, n| d - *n * d.dot(*n));
    f.local(w + d) - from
}

/// A typed distance along the current move, or coordinates.
fn displacement(app: &App, text: &str, from: DVec3, now: DVec3) -> Option<DVec3> {
    let f = app.frame();
    let to = app.coordinates(text, from).map(|p| p - from).or_else(|| {
        let dir = if now.length() > 1e-9 { now } else { app.lock.map_or(now, |i| AXES[i]) };
        app.unit.parse(text).and_then(|l| f.along(dir, l))
    });
    to.filter(|d| d.length() > 1e-6)
}

impl Tool for Move {
    fn hint(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle => (
                "Seçimi, köşeyi, kenarı ya da yüzeyi tut · Ctrl: kopyala, iki kez: çoklu · Alt: katlama, kutu üzerinde tutamaçlar",
                "Grab the selection, a corner, an edge or a face · Ctrl: copy, twice: stamp · Alt: folding, on a box its grips",
            ),
            State::Drag { .. } => (
                "Hedefi tıkla ya da yaz: 2,5 · [x;y;z] · <x;y;z> · Ctrl: kopyala, sonra 5x ya da /5 · Ok tuşları: eksen · Alt: katla",
                "Click the target or type 2.5 · [x,y,z] · <x,y,z> · Ctrl: copy, then 5x or /5 · Arrows: axis · Alt: fold",
            ),
            State::Turn(_) => ("Açıyı göster ya da yaz + Enter · Ctrl: kopyala", "Set the angle or type it + Enter · Ctrl: copy"),
            State::Place { .. } => {
                ("Yerleştirilecek noktayı tıkla · Esc: vazgeç", "Click where to put it · Esc: cancel")
            }
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match std::mem::take(&mut self.state) {
            State::Idle => {
                let boxed = self.boxed(app);
                if let Some((items, cage)) = &boxed {
                    if let Some((c, axis, h)) = handle_at(app, cage, e.pos)
                        && let Some(mut grab) = Grab::of(app, items.clone())
                    {
                        if self.copy != Copying::No {
                            grab.toggle_copy(app);
                        }
                        let f = app.frame();
                        let (c, h) = (f.world(c), f.world(h));
                        self.state = State::Turn(Turn::new(c, axis, (h - c).normalize(), Box::new(grab)));
                        return;
                    }
                    if let Some(from) = self.grip(app, cage, e.pos)
                        && let Some(grab) = Grab::of(app, items.clone())
                    {
                        self.start(app, grab, from);
                        return;
                    }
                }
                let from = app.section_hold(e.pos).unwrap_or(e.snap.p);
                if let Some(grab) = Grab::under(app, e) {
                    self.start(app, grab, from);
                }
            }
            State::Drag { from, mut grab, limits } => {
                if self.copy == Copying::Stamp && grab.copying() {
                    if grab.finish(app) {
                        app.retypable = false;
                        grab.hold_again(app);
                        self.last = None;
                        self.state = State::Drag { from, grab, limits };
                    }
                } else {
                    self.finish(app, grab, from, None);
                }
            }
            State::Turn(mut t) => {
                self.last = t.finish(app).then_some(Last::Turn(t));
                self.copy = Copying::No;
            }
            State::Place { what: Thing::Def(def), .. } => {
                if app.doc.can_place(def) {
                    let tag = app.current_tag();
                    app.edit_doc(|d| d.insts.push(Inst { tag, ..Inst::new(def, DAffine3::from_translation(e.snap.p)) }));
                    app.sel = HashSet::from([Item::Inst(app.doc.insts.len() as u32 - 1)]);
                }
            }
            State::Place { what: Thing::Clip(clip, hold), .. } => {
                let by = clip.in_place(&app.doc);
                let to = DAffine3::from_translation(e.snap.p - by.transform_point3(hold));
                app.paste_at(&clip, &(to * by));
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        match &mut self.state {
            State::Drag { from, grab, limits } => {
                // With no direction left there is no choice but to fold.
                let free = self.fold || grab.copying() || limits.is_empty() || limits.len() > 2;
                let d = if free { e.snap.p - *from } else { within(app, e, *from, limits) };
                grab.set(app, DAffine3::from_translation(d));
            }
            State::Turn(t) => t.moved(app, e),
            State::Idle => {
                if !app.sel.is_empty() {
                    self.near = None;
                } else if let Some(Item::Inst(i)) = app.item_at(e.pos) {
                    self.near = Some(i);
                } else if let Some((_, c)) = self.boxed(app) {
                    let at: Vec<Pos2> = c.grips().into_iter().filter_map(|g| app.project(c.at(g))).collect();
                    if !eframe::egui::Rect::from_points(&at).expand(12.0).contains(e.pos) {
                        self.near = None;
                    }
                } else {
                    self.near = None;
                }
            }
            State::Place { .. } => {}
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        match &mut self.state {
            State::Turn(t) => {
                if !t.typed(app, text) {
                    return false;
                }
                if let State::Turn(mut t) = std::mem::take(&mut self.state) {
                    self.last = t.finish(app).then_some(Last::Turn(t));
                    self.copy = Copying::No;
                }
                true
            }
            State::Drag { from, grab, .. } => {
                let now = grab.xf().translation;
                let array = Array::parse(text).filter(|_| grab.copying() && now.length() > 1e-6);
                if array.is_none() {
                    let Some(d) = displacement(app, text, *from, now) else { return false };
                    grab.set(app, DAffine3::from_translation(d));
                }
                if let State::Drag { from, grab, .. } = std::mem::take(&mut self.state) {
                    self.finish(app, grab, from, array);
                }
                true
            }
            _ => false,
        }
    }
    /// Another distance, or for a copy the number of them.
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let m = match &mut self.last {
            Some(Last::Turn(t)) => return t.retyped(app, text),
            Some(Last::Move(m)) => m,
            None => return false,
        };
        let array = Array::parse(text).filter(|_| m.grab.copying());
        let by = if array.is_some() { Some(m.by) } else { displacement(app, text, m.from, m.by) };
        let Some(by) = by else { return false };
        let array = array.or(m.array);
        let done = m.grab.again(app, &places(by, array));
        if done {
            (m.by, m.array) = (by, array);
        }
        done
    }
    fn ctrl(&mut self, app: &mut App) {
        match &mut self.state {
            State::Idle => {
                self.copy = match self.copy {
                    Copying::No => Copying::Once,
                    Copying::Once => Copying::Stamp,
                    Copying::Stamp => Copying::No,
                }
            }
            State::Drag { grab, .. } | State::Turn(Turn { grab, .. }) => {
                grab.toggle_copy(app);
                self.copy = Copying::No;
            }
            State::Place { .. } => {}
        }
    }
    fn alt(&mut self, app: &mut App) {
        if matches!(self.state, State::Idle) && self.boxed(app).is_some() {
            self.grips.0 = (self.grips.0 + 1) % 4;
        } else if matches!(self.state, State::Idle | State::Drag { .. }) {
            self.fold = !self.fold;
            let (on, off) = (
                app.t("Otomatik katlama açık: yüzeyler gerektiğinde katlanır", "Auto-fold on: faces fold as needed"),
                app.t("Otomatik katlama kapalı: yüzeyler düz kalır", "Auto-fold off: faces stay flat"),
            );
            app.note = if self.fold { on } else { off }.into();
        }
    }
    fn cancel(&mut self, app: &mut App) {
        self.copy = Copying::No;
        self.near = None;
        if let State::Drag { mut grab, .. } | State::Turn(Turn { mut grab, .. }) = std::mem::take(&mut self.state) {
            grab.abandon(app);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Uzunluk", "Length")
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn snapping(&self) -> Snapping<'_> {
        match &self.state {
            State::Drag { from, grab, .. } => Snapping { anchor: Some(*from), axes: true, held: Some(grab), ..Default::default() },
            State::Turn(t) => t.snapping(),
            _ => Snapping::default(),
        }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Drag { from, grab, .. } => {
                let d = grab.xf().translation;
                let along = (0..3).find(|&i| d.length() > 1e-9 && d.normalize().dot(AXES[i]).abs() > 1.0 - 1e-9);
                let on = (*from + d).distance(e.snap.p) < 1e-9;
                let c = if on { e.snap.line_color() } else { along.map_or(PREVIEW, |i| AXIS_COLORS[i]) };
                app.seg(p, *from, *from + d, Stroke::new(if on && e.snap.via.locked { 3.8 } else { 1.8 }, c));
                grab.draw_ghost(app, p);
                let plus = if !grab.copying() { "" } else if self.copy == Copying::Stamp { "++ " } else { "+ " };
                app.measured(p, e, &format!("{plus}{}", app.unit.fmt(app.frame().len(d))));
            }
            State::Turn(t) => {
                t.overlay(app, p, e);
                return;
            }
            State::Place { what, ghost } => {
                app.draw_ghost(p, ghost, &DAffine3::from_translation(e.snap.p));
                if let Thing::Def(def) = what {
                    app.tip(p, e, app.doc.name(*def));
                }
            }
            State::Idle => {
                match self.copy {
                    Copying::No => {}
                    Copying::Once => app.tip(p, e, "+"),
                    Copying::Stamp => app.tip(p, e, "++"),
                }
                let boxed = self.boxed(app);
                if app.sel.is_empty() && (e.snap.kind != Kind::End || boxed.is_some()) {
                    app.tint_unit(p, &app.unit_at(e.pos));
                }
                if let Some((_, cage)) = boxed {
                    if self.draw_grips(app, p, &cage, e.pos) || app.sel.is_empty() {
                        return;
                    }
                } else if app.sel.is_empty() && e.snap.kind != Kind::End {
                    return;
                }
            }
        }
        app.mark_snap(p, e);
    }
}

impl Move {
    /// Returns whether the pointer is on one of them.
    fn draw_grips(&self, app: &App, p: &Painter, cage: &Cage, pos: Pos2) -> bool {
        let handle = handle_at(app, cage, pos);
        let grip = self.grip(app, cage, pos).filter(|_| handle.is_none());
        let cross = |at: DVec3, r: f32, s: Stroke| {
            if let Some(q) = app.project(at) {
                p.line_segment([q - vec2(r, 0.0), q + vec2(r, 0.0)], s);
                p.line_segment([q - vec2(0.0, r), q + vec2(0.0, r)], s);
            }
        };
        for g in self.grip_points(cage) {
            cross(cage.at(g), 4.0, Stroke::new(1.5, Color32::from_rgb(70, 80, 100)));
        }
        if let Some(q) = grip.and_then(|g| app.project(g)) {
            p.circle(q, 5.0, Color32::from_rgb(150, 60, 200), Stroke::new(1.5, Color32::WHITE));
        }
        let red = Color32::from_rgb(214, 48, 49);
        if let Some((_, _, at)) = handles(app, cage, pos) {
            at.into_iter().for_each(|h| cross(h, 6.0, Stroke::new(2.0, red)));
        }
        if let Some((c, _, h)) = handle {
            app.seg(p, c, h, Stroke::new(1.0, red));
            if let Some(q) = app.project(h) {
                p.circle_stroke(q, 9.0, Stroke::new(2.0, red));
            }
        }
        handle.is_some() || grip.is_some()
    }
}
