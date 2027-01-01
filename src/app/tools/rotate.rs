//! Turning about an axis, with a protractor; also used by the handles of the move tool.

use super::entry::{Array, angle};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::grab::Grab;
use crate::app::snap::{AXES, AXIS_COLORS, Kind, Snapping};
use crate::geom::{Basis, Plane};
use eframe::egui::{Color32, Key, Mesh, Painter, Pos2, Stroke};
use glam::{DAffine3, DQuat, DVec3};
use std::f64::consts::{PI, TAU};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Döndür",
    en: "Rotate",
    key: Some(Key::Q),
    icon: |i| {
        let arc = |a: f32, b: f32| -> Vec<(f32, f32)> {
            (0..=16)
                .map(|k| (a + (b - a) * k as f32 / 16.0).sin_cos())
                .map(|(s, c)| (12. + 8.5 * c, 12. + 8.5 * s))
                .collect()
        };
        i.line(&arc(-2.6, -0.5));
        i.line(&arc(0.54, 2.64));
        i.accent(&[(19.9, 3.6), (19.5, 7.9), (15.3, 7.5)]);
        i.accent(&[(4.1, 20.4), (4.5, 16.1), (8.7, 16.5)]);
        i.dot(12., 12., 1.8);
    },
    make: || Box::new(Rotate::default()),
};

/// Radius of the protractor in screen points.
const RADIUS: f32 = 62.0;

/// A protractor in the world.
#[derive(Clone, Copy)]
pub struct Dial {
    pub centre: DVec3,
    /// Unit normal, which is what things turn about.
    pub axis: DVec3,
}

impl Dial {
    fn plane(&self) -> Plane {
        Plane::new(self.centre, self.axis)
    }
    /// Direction from the centre to the pointer within the dial's plane.
    fn towards(&self, app: &App, e: &Pointer) -> Option<DVec3> {
        let v = if e.snap.kind.exact() {
            app.frame().world(e.snap.p)
        } else {
            let ray = app.ray(e.pos);
            ray.at(ray.plane(&self.plane()).filter(|t| *t > 0.0 && *t < app.camera.farthest())?)
        } - self.centre;
        (v - self.axis * v.dot(self.axis)).try_normalize()
    }
    /// Angle from `zero` to the pointer: exact on corners, else near the dial in the steps
    /// chosen for angles, and in tenths of a degree further out.
    pub fn read(&self, app: &App, e: &Pointer, zero: DVec3) -> Option<f64> {
        let v = self.towards(app, e)?;
        let a = zero.cross(v).dot(self.axis).atan2(zero.dot(v));
        if e.snap.kind.point() {
            return Some(a);
        }
        let near = app.camera.project(self.centre, app.rect).is_some_and(|c| c.distance(e.pos) < RADIUS * 1.2);
        let step = if near && app.unit.snap_angle { app.unit.angle_step.to_radians() } else { PI / 1800.0 };
        Some((a / step).round() * step)
    }
    pub fn turned(&self, v: DVec3, angle: f64) -> DVec3 {
        DQuat::from_axis_angle(self.axis, angle) * v
    }
    /// The turn in active coordinates.
    fn turn(&self, app: &App, angle: f64) -> DAffine3 {
        let (w, c) = (app.doc.xf(), DAffine3::from_translation(self.centre));
        w.inverse() * c * DAffine3::from_quat(DQuat::from_axis_angle(self.axis, angle)) * c.inverse() * w
    }
    pub fn color(&self, app: &App) -> Color32 {
        let f = app.frame();
        let along = |i: &usize| f.vector(AXES[*i]).normalize().dot(self.axis).abs() > 1.0 - 1e-9;
        (0..3).find(along).map_or(Color32::from_rgb(60, 60, 70), |i| AXIS_COLORS[i])
    }
    pub fn draw(&self, app: &App, p: &Painter, zero: DVec3) {
        let at = |v: DVec3| app.camera.project(self.centre + v, app.rect);
        let Some(c) = at(DVec3::ZERO) else { return };
        let r = app.camera.span(self.centre, app.rect, RADIUS as f64);
        let color = self.color(app);
        let ring = |k: f64, w: f32| {
            let pts: Option<Vec<Pos2>> = (0..=48).map(|i| at(self.turned(zero, i as f64 / 48.0 * TAU) * r * k)).collect();
            if let Some(pts) = pts {
                p.line(pts, Stroke::new(w, color));
            }
        };
        if let Some(pts) = (0..36).map(|i| at(self.turned(zero, i as f64 / 36.0 * TAU) * r)).collect::<Option<Vec<_>>>() {
            fan(p, c, &pts, true, color.gamma_multiply(0.10));
        }
        ring(1.0, 2.0);
        ring(0.62, 1.0);
        // Where the angle settles near the dial, unless those places are too close together.
        let u = app.unit;
        let step = if u.snap_angle && u.angle_step >= 5.0 { u.angle_step } else { 15.0 };
        for i in 0..(360.0 / step).ceil() as u32 {
            let a = i as f64 * step;
            let v = self.turned(zero, a.to_radians()) * r;
            let inner = if a % 90.0 == 0.0 { 0.62 } else { 0.86 };
            if let (Some(a), Some(b)) = (at(v * inner), at(v)) {
                p.line_segment([a, b], Stroke::new(1.0, color));
            }
        }
        p.circle_filled(c, 3.0, color);
    }
}

/// A turn in progress or finished.
pub struct Turn {
    dial: Dial,
    zero: DVec3,
    angle: f64,
    pub grab: Box<Grab>,
    array: Option<Array>,
}

impl Turn {
    /// Starts from a handle: world centre, axis and the direction of the handle.
    pub fn new(centre: DVec3, axis: DVec3, zero: DVec3, grab: Box<Grab>) -> Self {
        Self { dial: Dial { centre, axis }, zero, angle: 0.0, grab, array: None }
    }
    pub fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let Some(a) = self.dial.read(app, e, self.zero) {
            self.angle = a;
            self.grab.set(app, self.dial.turn(app, a));
        }
    }
    /// Keeps the turn; true when there was one, which may then be retyped.
    pub fn finish(&mut self, app: &mut App) -> bool {
        if self.angle.abs() < 1e-9 || (!self.grab.copying() && (self.angle.abs() - TAU).abs() < 1e-9) {
            self.grab.abandon(app);
            return false;
        }
        let places = self.places(app);
        self.grab.place(app, &places)
    }
    fn places(&self, app: &App) -> Vec<DAffine3> {
        Array::steps(self.array).into_iter().map(|t| self.dial.turn(app, self.angle * t)).collect()
    }
    /// An angle in the direction things are turning already; copies may also become an array.
    fn read(&mut self, text: &str) -> bool {
        if let Some(a) = Array::parse(text) {
            if self.grab.copying() {
                self.array = Some(a);
            }
            return self.grab.copying() && self.angle != 0.0;
        }
        let Some(a) = angle(text).filter(|a| *a != 0.0) else { return false };
        self.angle = if self.angle < 0.0 { -a } else { a };
        true
    }
    pub fn typed(&mut self, app: &mut App, text: &str) -> bool {
        let ok = self.read(text);
        if ok {
            self.grab.set(app, self.dial.turn(app, self.angle));
        }
        ok
    }
    pub fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let old = (self.angle, self.array);
        let done = self.read(text) && {
            let places = self.places(app);
            self.grab.again(app, &places)
        };
        if !done {
            (self.angle, self.array) = old;
        }
        done
    }
    pub fn snapping(&self) -> Snapping<'_> {
        Snapping { held: Some(&self.grab), ..Default::default() }
    }
    pub fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let d = &self.dial;
        d.draw(app, p, self.zero);
        self.grab.draw_ghost(app, p);
        let c = d.color(app);
        let reach = reach(app, d.centre);
        let at = |v: DVec3| app.camera.project(d.centre + v * reach, app.rect);
        let n = 1 + (self.angle.abs() / 0.1) as usize;
        let pts: Option<Vec<Pos2>> = (0..=n).map(|i| at(d.turned(self.zero, self.angle * i as f64 / n as f64) * 0.35)).collect();
        if let (Some(c0), Some(pts)) = (at(DVec3::ZERO), pts) {
            fan(p, c0, &pts, false, c.gamma_multiply(0.25));
        }
        world_seg(app, p, d.centre, d.centre + self.zero * reach, Stroke::new(1.2, c));
        world_seg(app, p, d.centre, d.centre + d.turned(self.zero, self.angle) * reach, Stroke::new(2.0, c));
        let plus = if self.grab.copying() { "+ " } else { "" };
        app.measured(p, e, &format!("{plus}{}", app.unit.angle(self.angle.abs())));
    }
}

/// World length of the lines drawn from the centre.
pub fn reach(app: &App, centre: DVec3) -> f64 {
    app.camera.span(centre, app.rect, app.rect.height() as f64 * 0.4)
}

/// Triangles from `c` to consecutive points.
pub fn fan(p: &Painter, c: Pos2, pts: &[Pos2], closed: bool, color: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    pts.iter().for_each(|q| m.colored_vertex(*q, color));
    let n = pts.len() as u32;
    for i in 0..if closed { n } else { n - 1 } {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(m);
}
pub fn world_seg(app: &App, p: &Painter, a: DVec3, b: DVec3, s: Stroke) {
    if let Some(q) = app.camera.project_seg(a, b, app.rect) {
        p.line_segment(q, s);
    }
}

#[derive(Default)]
struct Rotate {
    state: State,
    /// Normal of the plane last pointed at, in the world.
    plane: Option<DVec3>,
    /// The next turn leaves a copy behind.
    copy: bool,
    last: Option<Turn>,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// The centre is set; the next click gives the direction the angle starts from.
    Arm {
        dial: Dial,
        /// The axis was dragged out, so the pointer no longer decides on it.
        custom: bool,
        grab: Box<Grab>,
    },
    Turn(Turn),
}

/// Normal, in the world, of the plane the protractor lies in at the pointer.
pub fn plane_at(app: &App, e: &Pointer) -> DVec3 {
    let f = app.frame();
    if let Some(n) = e.snap.n {
        return f.normal(n);
    }
    // Over nothing: the ground, unless it is seen edge-on.
    let facing = |i: usize| f.normal(AXES[i]).dot(app.camera.forward()).abs();
    let i = if facing(2) > 0.2 { 2 } else { (0..3).max_by(|a, b| facing(*a).total_cmp(&facing(*b))).unwrap_or(2) };
    f.normal(AXES[i])
}
pub fn locked(app: &App) -> Option<DVec3> {
    app.lock.map(|i| app.frame().vector(AXES[i]).normalize()).or_else(|| app.infer.down_axis())
}

impl Rotate {
    fn axis(&self, app: &App, e: &Pointer) -> DVec3 {
        let held = self.plane.filter(|_| e.mods.shift);
        locked(app).or(held).unwrap_or_else(|| plane_at(app, e))
    }
    /// The protractor while the starting direction is being chosen, and that direction.
    fn arm(app: &App, e: &Pointer, dial: &Dial, custom: bool) -> (Dial, DVec3) {
        let dial = Dial { axis: locked(app).filter(|_| !custom).unwrap_or(dial.axis), ..*dial };
        let zero = Basis::new(dial.centre, dial.axis).u;
        let a = dial.read(app, e, zero).unwrap_or(0.0);
        (dial, dial.turned(zero, a))
    }
    fn finish(&mut self, app: &mut App, mut t: Turn) {
        self.last = t.finish(app).then_some(t);
        self.copy = false;
    }
}

impl Tool for Rotate {
    fn hint(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle => (
                "Dönme merkezini tıkla · Sürükle: eksen belirle · Ok tuşları: düzlem · Shift: düzlemi koru · Ctrl: kopyala",
                "Click the centre · Drag: set the axis · Arrows: plane · Shift: keep the plane · Ctrl: copy",
            ),
            State::Arm { .. } => ("Açının başlayacağı yönü tıkla", "Click where the angle starts"),
            State::Turn(_) => (
                "Açıyı göster ya da yaz (30, 3:12) + Enter · Ctrl: kopyala · Sonra 6x ya da /6: dizi",
                "Set the angle or type it (30, 3:12) + Enter · Ctrl: copy · Then 6x or /6: array",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match std::mem::take(&mut self.state) {
            State::Idle => {
                let Some(mut grab) = Grab::under(app, e) else {
                    app.note = app.t("Önce bir şey seç ya da üzerine tıkla", "Select something first, or click on it").into();
                    return;
                };
                if self.copy {
                    grab.toggle_copy(app);
                }
                let dial = Dial { centre: app.frame().world(e.snap.p), axis: self.axis(app, e) };
                self.state = State::Arm { dial, custom: false, grab: Box::new(grab) };
            }
            State::Arm { dial, custom, grab } => {
                let (dial, zero) = Self::arm(app, e, &dial, custom);
                app.lock = None;
                app.infer.release_down();
                self.state = State::Turn(Turn { dial, zero, angle: 0.0, grab, array: None });
            }
            State::Turn(t) => self.finish(app, t),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        match &mut self.state {
            State::Idle => {
                if !e.mods.shift {
                    self.plane = Some(plane_at(app, e));
                }
            }
            State::Arm { dial, custom, .. } => {
                if app.press.is_some_and(|q| q.distance(e.pos) > 6.0) {
                    let v = locked(app).unwrap_or(app.frame().world(e.snap.p) - dial.centre);
                    if let Some(v) = v.try_normalize() {
                        (dial.axis, *custom) = (v, true);
                    }
                }
            }
            State::Turn(t) => t.moved(app, e),
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        match &self.state {
            // Dragging from the centre has set the axis.
            State::Arm { .. } if e.dragged => {
                app.lock = None;
                app.infer.release_down();
            }
            State::Turn(t) if e.dragged && t.angle != 0.0 => self.press(app, e),
            _ => {}
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let State::Turn(t) = &mut self.state else { return false };
        if !t.typed(app, text) {
            return false;
        }
        if let State::Turn(t) = std::mem::take(&mut self.state) {
            self.finish(app, t);
        }
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        self.last.as_mut().is_some_and(|t| t.retyped(app, text))
    }
    fn ctrl(&mut self, app: &mut App) {
        match &mut self.state {
            State::Idle => self.copy = !self.copy,
            State::Arm { grab, .. } | State::Turn(Turn { grab, .. }) => grab.toggle_copy(app),
        }
    }
    fn cancel(&mut self, app: &mut App) {
        self.copy = false;
        if let State::Arm { mut grab, .. } | State::Turn(Turn { mut grab, .. }) = std::mem::take(&mut self.state) {
            grab.abandon(app);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Açı", "Angle")
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn snapping(&self) -> Snapping<'_> {
        if let State::Turn(t) = &self.state { t.snapping() } else { Snapping::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Idle => {
                if app.sel.is_empty() && e.snap.kind != Kind::End {
                    app.tint_unit(p, &app.unit_at(e.pos));
                }
                let dial = Dial { centre: app.frame().world(e.snap.p), axis: self.axis(app, e) };
                dial.draw(app, p, Basis::new(dial.centre, dial.axis).u);
                if self.copy {
                    app.tip(p, e, "+");
                }
            }
            State::Arm { dial, custom, .. } => {
                let (dial, zero) = Self::arm(app, e, dial, *custom);
                dial.draw(app, p, zero);
                let reach = reach(app, dial.centre);
                let c = dial.color(app);
                if app.press.is_some() && *custom {
                    world_seg(app, p, dial.centre - dial.axis * reach, dial.centre + dial.axis * reach, Stroke::new(2.0, c));
                } else {
                    world_seg(app, p, dial.centre, dial.centre + zero * reach, Stroke::new(2.0, c));
                }
            }
            State::Turn(t) => t.overlay(app, p, e),
        }
        app.mark_snap(p, e);
    }
}
