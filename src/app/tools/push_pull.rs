//! Extruding faces.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::doc::Doc;
use crate::render::Item;
use eframe::egui::{Key, Painter};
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
    /// World distance of the previous use, repeated by a double click.
    last: f64,
    /// The operation finished last, for retyping its distance.
    done: Option<Pull>,
}

#[derive(Clone, Copy)]
struct Pull {
    face: u32,
    /// Where the face was grabbed, and its normal.
    from: DVec3,
    n: DVec3,
    /// Distance so far, in local units along `n`.
    d: f64,
}

struct Op {
    base: Doc,
    pull: Pull,
}

impl Op {
    fn set(&mut self, app: &mut App, d: f64) {
        let far = 1e4 / app.frame().len(self.pull.n);
        let d = d.clamp(-far, far);
        if (d - self.pull.d).abs() > 1e-9 {
            self.pull.d = d;
            app.doc.model = self.base.model.clone();
            app.doc.model.push_pull(self.pull.face, d);
            app.touch_model();
        }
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
        let done = op.pull.d.abs() > 1e-6;
        if done {
            self.last = op.pull.d * app.frame().len(op.pull.n);
            self.done = Some(op.pull);
            app.sel.clear();
            app.commit(op.base);
            app.offer_retype();
        } else {
            app.restore(op.base);
        }
        done
    }
    fn grab(app: &App, e: &Pointer) -> Option<Op> {
        let face = app.face_at(e.pos)?;
        let f = app.doc.model.face(face)?;
        let from = app.on_plane(e.pos, &app.doc.model.plane(f)).unwrap_or(e.snap.p);
        Some(Op { base: app.doc.clone(), pull: Pull { face, from, n: f.n, d: 0.0 } })
    }
}

impl Tool for PushPull {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.op.is_none() {
            (
                "Bir yüzeyi tıkla · Çift tıkla: son mesafeyi tekrarla",
                "Click a face · Double-click: repeat last distance",
            )
        } else {
            ("Mesafeyi göster ya da yaz + Enter", "Set the distance or type it + Enter")
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let Some(op) = self.op.take() {
            self.finish(app, op);
        } else {
            self.op = Self::grab(app, e);
            if self.op.is_none() {
                app.hint_locked(e.pos);
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(op) = &mut self.op else { return };
        let f = app.frame();
        let Pull { from, n, .. } = op.pull;
        let height = |p: DVec3| (p - from).dot(n);
        // Heights of other corners are available as references, except the face's own.
        let level = op
            .base
            .model
            .verts()
            .map(|(_, p)| p)
            .chain(app.rest.verts.iter().map(|v| f.local(v.1)))
            .filter(|p| height(*p).abs() > 1e-6)
            .filter_map(|p| {
                let d = app.project(p)?.distance(e.pos);
                (d < 9.0).then_some((d, height(p)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1);
        if let Some(d) = level.or_else(|| app.along_line(e.pos, from, n)) {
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
            if let Some(mut op) = Self::grab(app, e) {
                op.set_typed(app, self.last, 1.0);
                self.finish(app, op);
            }
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some(len) = app.unit.parse(text) else { return false };
        let Some(mut op) = self.op.take() else { return false };
        let heading = op.pull.d;
        op.set_typed(app, len, heading);
        self.finish(app, op);
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((pull, len)) = self.done.zip(app.unit.parse(text)) else { return false };
        let mut op = Op { base: app.doc.clone(), pull: Pull { d: 0.0, ..pull } };
        op.set_typed(app, len, pull.d);
        self.finish(app, op)
    }
    fn cancel(&mut self, app: &mut App) {
        if let Some(op) = self.op.take() {
            app.restore(op.base);
        }
    }
    fn busy(&self) -> bool {
        self.op.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(op) = &self.op {
            app.tip(p, e, &app.unit.fmt(app.frame().len(op.pull.n * op.pull.d)));
        } else if let Some(f) = app.face_at(e.pos) {
            app.tint_item(p, Item::Face(f));
        }
    }
}
