//! Extruding faces.

use super::shape::NEAR;
use super::still::Still;
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::doc::Doc;
use crate::model::Pull as How;
use crate::render::Item;
use eframe::egui::{Color32, Key, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "İt/Çek",
    en: "Push/Pull",
    key: Some(Key::P),
    icon: |i| {
        i.fill(&[(3., 16.), (12., 20.5), (21., 16.), (12., 11.5)]);
        i.accent(&[(12., 15.), (12., 3.)]);
        i.accent(&[(8.5, 6.5), (12., 3.), (15.5, 6.5)]);
    },
    make: || Box::new(PushPull::default()),
};

#[derive(Default)]
struct PushPull {
    op: Option<Op>,
    how: How,
    /// World distance of the previous use, repeated by a double click.
    last: f64,
    /// The operation finished last, for retyping its distance.
    done: Option<Pull>,
}

#[derive(Clone, Copy)]
struct Pull {
    face: u32,
    how: How,
    /// A point of the face, and its normal.
    from: DVec3,
    n: DVec3,
    /// Distance along `n` at which the pointer took hold.
    grip: f64,
    /// Distance asked for and reached so far, in local units along `n`.
    wanted: f64,
    d: f64,
    /// Whether something was in the way.
    limited: bool,
    /// The face at its new place.
    now: Option<u32>,
    /// It had been selected beforehand.
    picked: bool,
    /// Where pushing it would come out of its solid.
    floor: f64,
}

struct Op {
    base: Doc,
    pull: Pull,
    /// Missing when only a number is applied.
    still: Option<Still>,
    /// What the height is taken from.
    level: Option<Level>,
}

#[derive(Clone, Copy)]
enum Level {
    Point(DVec3),
    Edge(DVec3, DVec3),
    Face(DVec3),
}

impl Op {
    fn set(&mut self, app: &mut App, d: f64) {
        let far = 1e4 / app.frame().len(self.pull.n);
        let d = d.clamp(-far, far);
        if (d - self.pull.wanted).abs() > 1e-9 {
            self.pull.wanted = d;
            self.apply(app);
        }
    }
    fn apply(&mut self, app: &mut App) {
        app.doc.model = self.base.model.clone();
        let r = app.doc.model.push(self.pull.face, self.pull.wanted, self.pull.how);
        let tried = self.pull.wanted.abs() > 1e-6;
        self.pull.d = r.map_or(0.0, |r| r.dist);
        self.pull.limited = r.map_or(tried, |r| r.limited);
        self.pull.now = r.and_then(|r| r.face);
        app.touch_model();
    }
    /// A typed distance goes the way the face is already heading.
    fn set_typed(&mut self, app: &mut App, len: f64, heading: f64) {
        let sign = if heading < 0.0 { -1.0 } else { 1.0 };
        self.set(app, len * sign / app.frame().len(self.pull.n));
    }
}

impl PushPull {
    fn finish(&mut self, app: &mut App, op: Op) -> bool {
        app.lock = None;
        let p = op.pull;
        let len = p.d * app.frame().len(p.n);
        if p.limited {
            app.note = format!("{}: {}", app.t("Mesafe sınırlandı", "Distance limited to"), app.unit.fmt(len.abs()));
        }
        let done = p.d.abs() > 1e-6;
        if done {
            self.last = len;
            self.done = Some(p);
            app.sel.clear();
            app.sel.extend(p.now.filter(|_| p.picked).map(Item::Face));
            app.commit(op.base);
            app.offer_retype();
        } else {
            app.restore(op.base);
        }
        done
    }
    /// A face selected beforehand is used wherever the click is, else the one under the pointer.
    fn target(app: &App, e: &Pointer) -> Option<(u32, bool)> {
        match app.selected_faces()[..] {
            [f] => Some((f, true)),
            _ => app.face_at(e.pos).map(|f| (f, false)),
        }
    }
    fn grab(&self, app: &App, e: &Pointer) -> Option<Op> {
        let (face, picked) = Self::target(app, e)?;
        let m = &app.doc.model;
        let f = m.face(face)?;
        if m.is_curved(face) {
            return None;
        }
        let on = app.on_plane(e.pos, &m.plane(f)).filter(|_| app.face_at(e.pos) == Some(face));
        let from = on.unwrap_or(m.v(f.loops[0][0]));
        let grip = if on.is_some() { 0.0 } else { app.along_line(e.pos, from, f.n).unwrap_or(0.0) };
        let floor = m.clone().push(face, -1e6, How::Move).filter(|r| r.limited).map_or(f64::NEG_INFINITY, |r| r.dist);
        let pull = Pull {
            face, how: self.how, from, n: f.n, grip, wanted: 0.0, d: 0.0, limited: false, now: None, picked, floor,
        };
        Some(Op { base: app.doc.clone(), pull, still: Some(Still::new(app)), level: None })
    }
    /// Another way of doing the same, live.
    fn switch(&mut self, app: &mut App, how: How) {
        self.how = if self.how == how { How::Move } else { how };
        if let Some(op) = &mut self.op {
            op.pull.how = self.how;
            op.apply(app);
        }
    }
}

/// The height of whatever the pointer is on, as a distance along the face's normal.
fn level(app: &App, op: &Op, e: &Pointer) -> Option<(f64, Level)> {
    let (Pull { face, from, n, floor, .. }, f, still) = (op.pull, app.frame(), op.still.as_ref()?);
    let m = &still.doc.model;
    let height = |p: DVec3| (p - from).dot(n);
    let apart = |h: &f64| h.abs() > 1e-6;
    // Corners first, except the face's own.
    let around = app.rest.verts.iter().map(|v| f.local(v.1));
    let corner = m
        .verts()
        .map(|(_, p)| p)
        .chain(around)
        .filter(|p| apart(&height(*p)))
        .filter_map(|p| Some((app.project(p)?.distance(e.pos), p)))
        .filter(|x| x.0 < NEAR)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, p)) = corner {
        return Some((height(p), Level::Point(p)));
    }
    // Edges and faces only where all of them has one height; along others the pointer moves freely.
    let flat = |i: u32| m.edge(i).is_some_and(|x| (m.v(x.a) - m.v(x.b)).normalize().dot(n).abs() < 1e-6);
    if let Some((i, p)) = still.edge(app, e, flat)
        && let Some(x) = m.edge(i)
        && apart(&height(p))
    {
        return Some((height(p), Level::Edge(m.v(x.a), m.v(x.b))));
    }
    let (_, p, facing) = still.surface(app, e, face)?;
    let (h, free) = (height(p), app.along_line(e.pos, from, n)?);
    // A face looking the same way and lying where the pull is going, not merely behind it.
    let meant = facing.dot(n) > 1.0 - 1e-9 && apart(&h) && h * free > 0.0 && h > floor + 1e-3;
    meant.then_some((h, Level::Face(p)))
}

impl Tool for PushPull {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.op.is_some(), self.how) {
            (_, How::Keep) => (
                "Yeni hacim başlatılıyor: asıl yüzey yerinde kalır · Ctrl: normal",
                "Starting a new volume: the original face stays · Ctrl: normal",
            ),
            (_, How::Stretch) => (
                "Esnetiliyor: komşu yüzeyler birlikte uzar · Alt: normal",
                "Stretching: neighbouring faces are dragged along · Alt: normal",
            ),
            (false, _) => (
                "Bir yüzeyi tıkla · Çift tıkla: son mesafe · Ctrl: yeni hacim başlat · Alt: esnet",
                "Click a face · Double-click: last distance · Ctrl: new starting face · Alt: stretch",
            ),
            (true, _) => (
                "Mesafeyi göster ya da yaz + Enter · Başka köşe, kenar ya da yüzeyin hizasını yakala · Ctrl / Alt",
                "Set the distance or type it + Enter · Hover a corner, edge or face to match it · Ctrl / Alt",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let Some(op) = self.op.take() {
            self.finish(app, op);
            return;
        }
        self.op = self.grab(app, e);
        if self.op.is_none() {
            if Self::target(app, e).is_some_and(|t| app.doc.model.is_curved(t.0)) {
                app.note = app.t("Eğri yüzey itilip çekilemez", "A curved face cannot be pushed or pulled").into();
            } else {
                app.hint_locked(e.pos);
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(op) = &mut self.op else { return };
        let found = level(app, op, e);
        op.level = found.map(|x| x.1);
        let Pull { from, n, grip, .. } = op.pull;
        if let Some(d) = found.map(|x| x.0).or_else(|| {
            let k = app.frame().len(n);
            Some(app.unit.round((app.along_line(e.pos, from, n)? - grip) * k) / k)
        }) {
            op.set(app, d);
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.dragged && self.busy() {
            app.clear_input();
            self.press(app, e);
        }
        // A second quick click on a face repeats the last distance.
        if e.clicks == 2 && !e.dragged && self.last != 0.0 {
            self.cancel(app);
            app.rebuild();
            if let Some(mut op) = self.grab(app, e) {
                op.set_typed(app, self.last, 1.0);
                self.finish(app, op);
            }
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some(len) = app.unit.parse(text) else { return false };
        let Some(mut op) = self.op.take() else { return false };
        let heading = op.pull.wanted;
        op.set_typed(app, len, heading);
        self.finish(app, op);
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((pull, len)) = self.done.zip(app.unit.parse(text)) else { return false };
        let pull = Pull { wanted: 0.0, d: 0.0, limited: false, now: None, ..pull };
        let mut op = Op { base: app.doc.clone(), pull, still: None, level: None };
        op.set_typed(app, len, self.last);
        self.finish(app, op)
    }
    fn chosen(&mut self, _: &mut App) {
        self.how = How::Move;
    }
    fn ctrl(&mut self, app: &mut App) {
        self.switch(app, How::Keep);
    }
    fn alt(&mut self, app: &mut App) {
        self.switch(app, How::Stretch);
    }
    fn cancel(&mut self, app: &mut App) {
        if let Some(op) = self.op.take() {
            app.restore(op.base);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Mesafe", "Distance")
    }
    fn busy(&self) -> bool {
        self.op.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let Some(op) = &self.op else {
            if let Some((f, _)) = Self::target(app, e).filter(|t| !app.doc.model.is_curved(t.0)) {
                app.tint_item(p, Item::Face(f));
            }
            return;
        };
        let orange = Color32::from_rgb(235, 120, 20);
        let same = app.t(" · Aynı hizada", " · Same level");
        let mut text = app.unit.fmt(app.frame().len(op.pull.n * op.pull.d));
        match op.level {
            Some(Level::Edge(a, b)) => {
                app.seg(p, a, b, Stroke::new(3.0, orange));
                text += same;
            }
            Some(Level::Point(q) | Level::Face(q)) => {
                app.project(q).into_iter().for_each(|q| _ = p.circle(q, 4.5, orange, Stroke::new(1.5, Color32::WHITE)));
                text += same;
            }
            None => {}
        }
        if op.pull.limited {
            text += app.t(" · sınır", " · limit");
        }
        app.measured(p, e, &text);
    }
}
