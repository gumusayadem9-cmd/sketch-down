//! Standing somewhere in the model, and walking through it.

use super::{Pointer, Tool, ToolInfo, navigate};
use crate::app::App;
use crate::camera::Projection;
use crate::geom::Ray;
use eframe::egui::{Color32, CursorIcon, Painter, Pos2, Stroke, vec2};
use glam::DVec3;

pub static POSITION: ToolInfo = ToolInfo {
    tr: "Kamerayı yerleştir",
    en: "Position camera",
    key: None,
    icon: |i| {
        i.disc(12., 6., 3.);
        i.fill(&[(8., 11.), (16., 11.), (14.5, 18.), (9.5, 18.)]);
        i.accent(&[(6., 21.5), (18., 21.5)]);
    },
    make: || Box::new(Position::default()),
};

pub static WALK: ToolInfo = ToolInfo {
    tr: "Yürü",
    en: "Walk",
    key: None,
    icon: |i| {
        i.disc(8.5, 8., 3.4);
        i.disc(9.5, 14., 2.);
        i.disc(16.5, 13., 3.4);
        i.disc(15.5, 19., 2.);
        i.accent(&[(13., 4.), (16., 2.), (19., 4.)]);
    },
    make: || Box::new(Walk::default()),
};

/// Applies a typed eye height at once.
pub fn type_eye_height(app: &mut App, text: &str) -> bool {
    let ok = app.unit.parse(text).is_some_and(|h| app.set_eye_height(h));
    if ok {
        app.stand();
        app.remember_view();
        app.camera.eye.z = app.floor(app.camera.eye) + app.nav.eye_height;
    }
    ok
}

/// Click: stand there. Drag: stand at the first point and look at the second.
#[derive(Default)]
struct Position {
    from: Option<DVec3>,
}

impl Tool for Position {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Tıkla: orada dur · Sürükle: ilk noktadan ikinciye bak · Yaz: göz yüksekliği",
            "Click: stand there · Drag: look from the first point to the second · Type an eye height",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.from = Some(app.frame().world(e.snap.p));
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        let Some(from) = self.from.take() else { return };
        let mut c = app.camera;
        let eye = from + DVec3::Z * app.nav.eye_height;
        let to = app.frame().world(e.snap.p) - eye;
        if c.projection != Projection::Perspective {
            c.set_projection(Projection::Perspective, from);
        }
        c.eye = eye;
        c.pitch = 0.0;
        if e.dragged && to.truncate().length() > 1e-6 {
            c.yaw = to.y.atan2(to.x);
            c.pitch = to.z.atan2(to.truncate().length());
        }
        app.fly_to(c, 0.8);
        app.set_tool(&navigate::LOOK);
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        app.unit.parse(text).is_some_and(|h| app.set_eye_height(h))
    }
    fn cancel(&mut self, _: &mut App) {
        self.from = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Göz yüksekliği", "Eye height")
    }
    fn busy(&self) -> bool {
        self.from.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let f = app.frame();
        let at = self.from.map_or(e.snap.p, |w| f.local(w));
        let eye = f.local(f.world(at) + DVec3::Z * app.nav.eye_height);
        let s = Stroke::new(1.5, Color32::from_rgb(222, 74, 60));
        app.seg(p, at, eye, s);
        if let Some(q) = app.project(eye) {
            p.circle_filled(q, 3.5, s.color);
        }
        if self.from.is_some() {
            app.seg(p, eye, e.snap.p, s);
        }
        app.mark_snap(p, e);
        app.measured(p, e, &format!("{}: {}", app.t("Göz yüksekliği", "Eye height"), app.unit.fmt(app.nav.eye_height)));
    }
}

/// Metres per second and radians per second for each 100 points between the press and the pointer.
const PACE: f64 = 1.6;
const TURN: f64 = 0.45;
/// Walls are not approached closer than this.
const BODY: f64 = 0.35;
/// What is lower is stepped onto.
const STEP: f64 = 0.5;

#[derive(Default)]
struct Walk {
    /// Where the button went down, and the height of the eye above the floor there.
    from: Option<(Pos2, f64)>,
}

impl Tool for Walk {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Basılı tut: yukarı/aşağı yürü, sağa/sola dön · Ctrl: koş · Shift: yüksel, yana kay · Alt: duvardan geç · Yaz: göz yüksekliği",
            "Hold: up/down walks, left/right turns · Ctrl: run · Shift: rise, sidestep · Alt: through walls · Type an eye height",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        app.stand();
        app.remember_view();
        let eye = app.camera.eye;
        self.from = Some((e.pos, eye.z - app.floor(eye)));
    }
    fn release(&mut self, _: &mut App, _: &Pointer) {
        self.from = None;
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        type_eye_height(app, text)
    }
    fn cancel(&mut self, _: &mut App) {
        self.from = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Göz yüksekliği", "Eye height")
    }
    fn busy(&self) -> bool {
        self.from.is_some()
    }
    fn tick(&mut self, app: &mut App, e: &Pointer, dt: f64) -> bool {
        let Some((from, lift)) = &mut self.from else { return false };
        // A few still pixels around the start; no jump after a long frame.
        let still = |x: f32| (x.abs() - 6.0).max(0.0) as f64 * x.signum() as f64 / 100.0;
        let (dx, dy, dt) = (still(e.pos.x - from.x), still(e.pos.y - from.y), dt.min(0.1));
        let pace = PACE * if e.mods.command { 4.0 } else { 1.0 } * dt;
        let ahead = DVec3::new(app.camera.yaw.cos(), app.camera.yaw.sin(), 0.0);
        let c = &mut app.camera;
        if e.mods.shift {
            *lift = (*lift - dy * pace).max(0.05);
            c.eye.z -= dy * pace;
            let side = c.right() * dx * pace;
            advance(app, side, *lift, e.mods.alt);
        } else {
            let turn = dx * TURN * dt;
            match c.projection {
                Projection::TwoPoint => c.yaw -= turn,
                _ => c.turn(turn, 0.0),
            }
            advance(app, ahead * -dy * pace, *lift, e.mods.alt);
        }
        // Climb and descend gently.
        let eye = app.camera.eye;
        let rise = app.floor(eye) + *lift - eye.z;
        app.camera.eye.z += rise * (dt * 9.0).min(1.0);
        true
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some((from, _)) = self.from {
            let s = Stroke::new(1.5, Color32::from_rgb(222, 74, 60));
            p.line_segment([from - vec2(8.0, 0.0), from + vec2(8.0, 0.0)], s);
            p.line_segment([from - vec2(0.0, 8.0), from + vec2(0.0, 8.0)], s);
            p.line_segment([from, e.pos], Stroke::new(1.0, s.color.gamma_multiply(0.5)));
        } else {
            let h = app.camera.eye.z - app.floor(app.camera.eye);
            app.measured(p, e, &format!("{}: {}", app.t("Göz yüksekliği", "Eye height"), app.unit.fmt(h)));
        }
    }
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Default
    }
}

/// Moves the eye level by `by` unless something as high as a step or as the eye stands in the way.
fn advance(app: &mut App, by: DVec3, lift: f64, ghost: bool) {
    let len = by.length();
    if len < 1e-9 {
        return;
    }
    let eye = app.camera.eye;
    let blocked = |h: f64| {
        let o = DVec3::new(eye.x, eye.y, eye.z - lift + h);
        app.raycast(&Ray { o, d: by / len }, |_| false).is_some_and(|r| r.t < len + BODY)
    };
    if ghost || !(blocked(lift) || (lift > STEP && blocked(STEP))) {
        app.camera.eye += by;
    }
}
