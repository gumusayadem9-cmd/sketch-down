//! Resizing by the grips of a box around the selection.

use super::entry::{list, number};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::cage::Cage;
use crate::app::grab::Grab;
use crate::app::selection::Pick;
use crate::app::snap::Snapping;
use crate::geom::Plane;
use eframe::egui::{Color32, Key, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};
use glam::{DAffine3, DVec3};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Ölçekle",
    en: "Scale",
    key: Some(Key::S),
    icon: |i| {
        i.fill(&[(3., 12.), (12., 12.), (12., 21.), (3., 21.)]);
        i.line(&[(3., 8.), (3., 3.), (21., 3.), (21., 21.), (16., 21.)]);
        i.accent(&[(12., 12.), (18., 6.)]);
        i.accent(&[(13.5, 6.), (18., 6.), (18., 10.5)]);
    },
    make: || Box::new(Scale::default()),
};

/// Nothing gets smaller than this, neither relatively nor in the world.
const LEAST: f64 = 1e-3;
const LEAST_SIZE: f64 = 1e-4;
const MOST: f64 = 1e4;

/// A modifier that works both tapped and held.
#[derive(Clone, Copy, Default)]
struct Toggle {
    on: bool,
    /// The key that switched it is still down.
    key: bool,
    /// And the pointer has moved since, so letting go switches back.
    held: bool,
}

impl Toggle {
    fn tap(&mut self) {
        *self = Self { on: !self.on, key: true, held: false };
    }
    fn moved(&mut self, down: bool) {
        if down {
            self.held = self.key;
        } else {
            *self = Self { on: self.on != self.held, key: false, held: false };
        }
    }
}

/// Which grip, and how it scales.
#[derive(Clone, Copy)]
struct Handle {
    cage: Cage,
    /// -1, 0 or 1 along each side of the box.
    grip: DVec3,
    /// About the box's centre instead of the opposite grip.
    centre: bool,
    uniform: bool,
}

impl Handle {
    /// The directions this grip scales.
    fn axes(&self) -> impl Iterator<Item = usize> + '_ {
        (0..3).filter(|&i| self.grip[i] != 0.0)
    }
    /// Corners scale evenly by themselves, the others on request; the toggle turns it around.
    fn even(&self) -> bool {
        let corner = self.axes().count() == (0..3).filter(|&i| !self.cage.flat.test(i)).count();
        (corner && self.axes().count() > 1) != self.uniform
    }
    /// The fixed point, as an argument for `Cage::at`.
    fn anchor(&self) -> DVec3 {
        if self.centre { DVec3::ZERO } else { -self.grip }
    }
    fn xf(&self, by: DVec3) -> DAffine3 {
        let a = DAffine3::from_translation(self.cage.inner(self.anchor()));
        self.cage.apply(a * DAffine3::from_scale(by) * a.inverse())
    }
    /// Factors along all three axes for one that applies to the grip's direction.
    fn same(&self, s: f64) -> DVec3 {
        let mut by = DVec3::ONE;
        for i in 0..3 {
            if self.cage.flat.test(i) {
                // Turning a flat shape over would only swap its sides.
                by[i] = if self.even() { s.abs() } else { 1.0 };
            } else if self.even() || self.grip[i] != 0.0 {
                by[i] = s;
            }
        }
        by
    }
    /// World length from the opposite grip to this one.
    fn length(&self, app: &App) -> f64 {
        app.dist(self.cage.at(-self.grip), self.cage.at(self.grip))
    }
    fn side(&self, app: &App, i: usize) -> f64 {
        app.dist(self.cage.at(-DVec3::AXES[i]), self.cage.at(DVec3::AXES[i]))
    }
    /// Smallest factor allowed along each axis.
    fn least(&self, app: &App) -> DVec3 {
        DVec3::from_array([0, 1, 2].map(|i| {
            let size = self.side(app, i);
            if self.cage.flat.test(i) { LEAST } else { LEAST.max(LEAST_SIZE / size).min(1.0) }
        }))
    }
    /// What the pointer asks for, before rounding: one factor per axis.
    fn point(&self, app: &App, e: &Pointer) -> Option<DVec3> {
        let (from, to) = (self.cage.at(self.anchor()), self.cage.at(self.grip));
        let snapped = e.snap.kind.exact();
        let axes: Vec<usize> = self.axes().collect();
        if self.even() || axes.len() == 1 {
            let f = app.frame();
            let v = f.vector(to - from);
            let s = if snapped {
                f.vector(e.snap.p - from).dot(v) / v.length_squared()
            } else {
                app.along_line(e.pos, from, to - from)?
            };
            return Some(self.same(s));
        }
        let p = if snapped {
            e.snap.p
        } else if let [i, j] = axes[..] {
            let n = self.cage.xf.matrix3.col(i).cross(self.cage.xf.matrix3.col(j));
            app.on_plane(e.pos, &Plane::new(to, n))?
        } else {
            let (f, ray) = (app.frame(), app.ray(e.pos));
            f.local(ray.at(ray.plane(&Plane::new(f.world(to), app.camera.forward()))?))
        };
        let inv = self.cage.xf.inverse();
        let (a, g, p) = (self.cage.inner(self.anchor()), self.cage.inner(self.grip), inv.transform_point3(p));
        let mut by = DVec3::ONE;
        axes.into_iter().for_each(|i| by[i] = (p[i] - a[i]) / (g[i] - a[i]));
        Some(by)
    }
    /// Factors from text: `2`, `-1`, `3m` for a target size, or one of these per axis.
    fn parse(&self, app: &App, text: &str) -> Option<DVec3> {
        let read = |s: &str, size: f64| {
            let s = s.trim();
            if s.ends_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',') {
                number(s)
            } else {
                app.unit.parse(s).map(|l| l / size)
            }
        };
        let parts = list(text);
        let axes: Vec<usize> = self.axes().collect();
        let by = if let [one] = parts[..] {
            self.same(read(one, self.length(app))?)
        } else if parts.len() == axes.len() {
            let mut by = DVec3::ONE;
            for (i, s) in axes.into_iter().zip(parts) {
                by[i] = read(s, self.side(app, i))?;
            }
            by
        } else {
            return None;
        };
        let ok = by.is_finite() && by.abs().cmpge(self.least(app)).all() && by.abs().max_element() <= MOST;
        ok.then_some(by)
    }
}

struct Op {
    handle: Handle,
    grab: Box<Grab>,
    by: DVec3,
}

impl Op {
    fn set(&mut self, app: &mut App, by: DVec3) -> bool {
        let xf = self.handle.xf(by);
        // Small details must not melt either.
        let ok = self.grab.survives(&xf);
        if ok {
            self.by = by;
            self.grab.set(app, xf);
        }
        ok
    }
}

#[derive(Default)]
struct Scale {
    op: Option<Op>,
    centre: Toggle,
    uniform: Toggle,
    last: Option<Op>,
}

const GRIP: f32 = 8.0;

impl Scale {
    /// The selection's box, and the grip under the pointer.
    fn hover(app: &App, pos: Pos2) -> (Option<Cage>, Option<DVec3>) {
        let Some(cage) = Cage::of(app, &app.sel, false) else { return (None, None) };
        let near = |g: DVec3| Some((app.project(cage.at(g))?.distance(pos), g));
        let grips = cage.grips().into_iter().filter(|g| *g != DVec3::ZERO).filter_map(near);
        let best = grips.filter(|x| x.0 < GRIP + 2.0).min_by(|a, b| a.0.total_cmp(&b.0));
        (Some(cage), best.map(|x| x.1))
    }
    fn finish(&mut self, app: &mut App, mut op: Op) {
        self.last = op.grab.finish(app).then_some(op);
    }
}

/// Whole and half factors attract; everything else is rounded to hundredths.
fn tidy(s: f64, reach: f64) -> f64 {
    let half = (s * 2.0).round() / 2.0;
    if half != 0.0 && (s - half).abs() * reach < 5.0 { half } else { (s * 100.0).round() / 100.0 }
}

impl Tool for Scale {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.op.is_none() {
            ("Bir nesne seç, sonra yeşil tutamaçlardan birini tıkla", "Select something, then click one of the green grips")
        } else {
            (
                "Oran yaz (2; -1; 1,5;2) ya da boyut (3m) + Enter · Ctrl: ortadan · Shift: orantılı/serbest",
                "Type a factor (2, -1, 1.5;2) or a size (3m) + Enter · Ctrl: about the centre · Shift: uniform on/off",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let Some(op) = self.op.take() {
            self.finish(app, op);
            return;
        }
        if let (Some(cage), Some(grip)) = Self::hover(app, e.pos) {
            if e.mods.command && !self.centre.key {
                self.centre.tap();
            }
            let handle = Handle { cage, grip, centre: self.centre.on, uniform: self.uniform.on };
            let Some(grab) = Grab::of(app, app.sel.clone()) else { return };
            self.op = Some(Op { handle, grab: Box::new(grab), by: DVec3::ONE });
        } else {
            let unit = app.unit_at(e.pos);
            if !unit.is_empty() {
                app.pick(unit, Pick::Replace);
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        self.centre.moved(e.mods.command);
        self.uniform.moved(e.mods.shift);
        let Some(op) = &mut self.op else { return };
        let how = (self.centre.on, self.uniform.on);
        if (op.handle.centre, op.handle.uniform) != how {
            (op.handle.centre, op.handle.uniform) = how;
        }
        let h = op.handle;
        let Some(by) = h.point(app, e) else { return };
        let reach = {
            let px = |g: DVec3| app.project(h.cage.at(g));
            px(h.anchor()).zip(px(h.grip)).map_or(1.0, |(a, b)| a.distance(b) as f64)
        };
        let exact = e.snap.kind.exact();
        let least = h.least(app);
        let scaled = |i: usize| h.even() || h.grip[i] != 0.0;
        let by = DVec3::from_array([0, 1, 2].map(|i| {
            let s = if exact || !scaled(i) { by[i] } else { tidy(by[i], reach) };
            s.abs().clamp(least[i], MOST) * if s < 0.0 { -1.0 } else { 1.0 }
        }));
        op.set(app, by);
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some(op) = &mut self.op else { return false };
        let Some(by) = op.handle.parse(app, text) else { return false };
        if !op.set(app, by) {
            return false;
        }
        if let Some(op) = self.op.take() {
            self.finish(app, op);
        }
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some(op) = &mut self.last else { return false };
        let Some(by) = op.handle.parse(app, text) else { return false };
        let xf = op.handle.xf(by);
        let done = op.grab.again(app, &[xf]);
        if done {
            op.by = by;
        }
        done
    }
    fn ctrl(&mut self, _: &mut App) {
        self.centre.tap();
    }
    fn shift(&mut self, _: &mut App) {
        self.uniform.tap();
    }
    fn cancel(&mut self, app: &mut App) {
        (self.centre, self.uniform) = Default::default();
        if let Some(mut op) = self.op.take() {
            op.grab.abandon(app);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Ölçek", "Scale")
    }
    fn busy(&self) -> bool {
        self.op.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { held: self.op.as_ref().map(|o| &*o.grab), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let Some(op) = &self.op else {
            if Self::hover(app, e.pos).1.is_none() {
                app.tint_unit(p, &app.unit_at(e.pos));
            }
            return;
        };
        let h = &op.handle;
        let axes = h.axes().map(|i| ["X", "Y", "Z"][i]).collect::<Vec<_>>().join(" ");
        let (label, by, size) = if h.even() || h.axes().count() == 1 {
            let i = h.axes().next().unwrap_or(0);
            (if h.even() { "" } else { &axes }, format!("{:.2}", op.by[i]), app.unit.fmt(h.length(app) * op.by[i].abs()))
        } else {
            let each = |f: &dyn Fn(usize) -> String| h.axes().map(f).collect::<Vec<_>>().join("; ");
            (&axes[..], each(&|i| format!("{:.2}", op.by[i])), each(&|i| app.unit.fmt(h.side(app, i) * op.by[i].abs())))
        };
        app.measured(p, e, format!("{label} {by}  ({size})").trim());
        if e.snap.kind.exact() {
            app.mark_snap(p, e);
        }
    }
    fn annotate(&self, app: &App, p: &Painter) {
        let shown = match &self.op {
            Some(op) => Some((op.handle.cage.moved(&op.grab.xf()), Some(op.handle))),
            None => Cage::of(app, &app.sel, false).map(|c| (c, None)),
        };
        let Some((cage, handle)) = shown else { return };
        for (a, b) in cage.edges() {
            app.seg(p, a, b, Stroke::new(1.5, Color32::from_rgb(232, 180, 20)));
        }
        let over = p.ctx().pointer_latest_pos().and_then(|q| Self::hover(app, q).1).filter(|_| handle.is_none());
        let hot = handle.map(|h| [h.grip, h.anchor()]).or(over.map(|g| [g, if self.centre.on { DVec3::ZERO } else { -g }]));
        for g in cage.grips() {
            let lit = hot.is_some_and(|h| h.contains(&g));
            if g == DVec3::ZERO && !lit {
                continue;
            }
            if let Some(q) = app.project(cage.at(g)) {
                let c = if lit { Color32::from_rgb(224, 50, 40) } else { Color32::from_rgb(60, 185, 70) };
                let r = Rect::from_center_size(q, vec2(GRIP, GRIP));
                p.rect(r, 1.0, c, Stroke::new(1.0, Color32::from_rgb(25, 60, 25)), StrokeKind::Middle);
            }
        }
    }
}
