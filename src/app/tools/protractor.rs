//! Protractor: angles, and guide lines at an angle.

use super::entry::angle;
use super::rotate::{Dial, fan, locked, plane_at, reach, world_seg};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Snapping;
use crate::geom::Basis;
use crate::note::{Note, What};
use eframe::egui::{Painter, Pos2, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Açıölçer",
    en: "Protractor",
    key: None,
    icon: |i| {
        let arc: Vec<(f32, f32)> = (0..=14).map(|k| (std::f32::consts::PI * k as f32 / 14.0).sin_cos()).map(|(s, c)| (12. - 9. * c, 17. - 9. * s)).collect();
        i.fill(&arc);
        i.accent(&[(12., 17.), (18.5, 7.)]);
        i.dot(12., 17., 1.6);
    },
    make: || Box::new(Protractor::default()),
};

struct Protractor {
    state: State,
    /// Normal of the plane last pointed at, in the world.
    plane: Option<DVec3>,
    /// Leave a guide line behind.
    guide: bool,
    /// What was measured last.
    last: Option<Sweep>,
}

impl Default for Protractor {
    fn default() -> Self {
        Self { state: State::Idle, plane: None, guide: true, last: None }
    }
}

#[derive(Default, Clone, Copy)]
enum State {
    #[default]
    Idle,
    /// The corner is set; the next click gives the first side.
    Arm(Dial),
    Turn(Sweep),
}

/// An angle; everything is in the world.
#[derive(Clone, Copy)]
struct Sweep {
    dial: Dial,
    zero: DVec3,
    angle: f64,
}

impl Protractor {
    fn axis(&self, app: &App, e: &Pointer) -> DVec3 {
        let held = self.plane.filter(|_| e.mods.shift);
        locked(app).or(held).unwrap_or_else(|| plane_at(app, e))
    }
    /// The first side towards the pointer.
    fn side(app: &App, e: &Pointer, dial: &Dial) -> (Dial, DVec3) {
        let dial = Dial { axis: locked(app).unwrap_or(dial.axis), ..*dial };
        let zero = Basis::new(dial.centre, dial.axis).u;
        let a = dial.read(app, e, zero).unwrap_or(0.0);
        (dial, dial.turned(zero, a))
    }
    fn finish(&mut self, app: &mut App, s: Sweep) -> bool {
        self.last = Some(s);
        app.lock = None;
        if self.guide {
            let (f, d) = (app.frame(), s.dial.turned(s.zero, s.angle));
            let p = f.local(s.dial.centre);
            if let Some(w) = What::line(p, f.local(s.dial.centre + d) - p) {
                app.put_note(Note::new(w));
                app.offer_retype();
            }
        }
        true
    }
}

impl Sweep {
    fn typed(mut self, text: &str) -> Option<Self> {
        let a = angle(text)?;
        self.angle = if self.angle < 0.0 { -a } else { a };
        Some(self)
    }
    fn draw(&self, app: &App, p: &Painter) {
        let d = &self.dial;
        d.draw(app, p, self.zero);
        let (c, reach) = (d.color(app), reach(app, d.centre));
        let at = |v: DVec3| app.camera.project(d.centre + v * reach, app.rect);
        let n = 1 + (self.angle.abs() / 0.1) as usize;
        let pts: Option<Vec<Pos2>> = (0..=n).map(|i| at(d.turned(self.zero, self.angle * i as f64 / n as f64) * 0.35)).collect();
        if let (Some(c0), Some(pts)) = (at(DVec3::ZERO), pts) {
            fan(p, c0, &pts, false, c.gamma_multiply(0.25));
        }
        world_seg(app, p, d.centre, d.centre + self.zero * reach, Stroke::new(1.2, c));
        world_seg(app, p, d.centre, d.centre + d.turned(self.zero, self.angle) * reach, Stroke::new(2.0, c));
    }
}

impl Tool for Protractor {
    fn hint(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle if self.guide => (
                "Açının köşesini tıkla · Ok tuşları: düzlem · Shift: düzlemi koru · Ctrl: kılavuz çizme, yalnızca ölç",
                "Click the corner of the angle · Arrows: plane · Shift: keep the plane · Ctrl: measure only, no guide",
            ),
            State::Idle => ("Açının köşesini tıkla · Ctrl: kılavuz çiz", "Click the corner of the angle · Ctrl: make a guide"),
            State::Arm(_) => ("Açının başladığı kenarı tıkla", "Click the side the angle starts from"),
            State::Turn(_) => ("Açıyı göster ya da yaz (30, 3:12) + Enter", "Set the angle or type it (30, 3:12) + Enter"),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match std::mem::take(&mut self.state) {
            State::Idle => {
                self.last = None;
                self.state = State::Arm(Dial { centre: app.frame().world(e.snap.p), axis: self.axis(app, e) });
            }
            State::Arm(dial) => {
                let (dial, zero) = Self::side(app, e, &dial);
                app.lock = None;
                app.infer.release_down();
                self.state = State::Turn(Sweep { dial, zero, angle: 0.0 });
            }
            State::Turn(s) => _ = self.finish(app, s),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        match &mut self.state {
            State::Idle if !e.mods.shift => self.plane = Some(plane_at(app, e)),
            State::Turn(s) => s.angle = s.dial.read(app, e, s.zero).unwrap_or(s.angle),
            _ => {}
        }
    }
    /// Three clicks; a drag only ever gives the first side.
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.dragged && matches!(self.state, State::Arm(_)) {
            self.press(app, e);
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let State::Turn(s) = self.state else { return false };
        let Some(s) = s.typed(text) else { return false };
        self.state = State::Idle;
        self.finish(app, s)
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        self.last.and_then(|s| s.typed(text)).is_some_and(|s| self.finish(app, s))
    }
    fn ctrl(&mut self, _: &mut App) {
        self.guide = !self.guide;
    }
    fn chosen(&mut self, _: &mut App) {
        self.guide = true;
    }
    fn cancel(&mut self, _: &mut App) {
        (self.state, self.last) = (State::Idle, None);
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Açı", "Angle")
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { on_axes: true, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Idle => {
                let dial = Dial { centre: app.frame().world(e.snap.p), axis: self.axis(app, e) };
                dial.draw(app, p, Basis::new(dial.centre, dial.axis).u);
            }
            State::Arm(dial) => {
                let (dial, zero) = Self::side(app, e, dial);
                dial.draw(app, p, zero);
                world_seg(app, p, dial.centre, dial.centre + zero * reach(app, dial.centre), Stroke::new(2.0, dial.color(app)));
            }
            State::Turn(s) => {
                s.draw(app, p);
                app.measured(p, e, &app.unit.angle(s.angle.abs()));
            }
        }
        app.mark_snap(p, e);
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if let (State::Idle, Some(s)) = (&self.state, &self.last)
            && let Some(q) = app.camera.project(s.dial.centre, app.rect)
        {
            app.label(p, q + eframe::egui::vec2(10.0, 10.0), &app.unit.angle(s.angle.abs()));
        }
    }
}
