//! Rectangles in any direction: one side first, then the width and the slope.

use super::shape::{NEAR, Outline, Start, axis_color, finish, on_point, outline, parse_angle};
use super::{Pointer, Tool, ToolInfo};
use crate::app::snap::Snapping;
use crate::app::{App, PREVIEW};
use crate::geom::Plane;
use eframe::egui::{Color32, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Döndürülmüş dikdörtgen",
    en: "Rotated rectangle",
    key: None,
    icon: |i| {
        i.fill(&[(3., 13.), (14., 4.), (21., 11.), (10., 20.)]);
        i.accent(&[(3., 13.), (10., 20.)]);
        i.dot(3., 13., 2.);
        i.dot(10., 20., 2.);
    },
    make: || Box::new(RotatedRect::default()),
};

#[derive(Default)]
struct RotatedRect {
    start: Option<Start>,
    side: Option<Side>,
    /// Slope under the pointer, which Shift holds.
    slope: f64,
    last: Option<(Side, f64, f64)>,
}

/// The first side, in the world.
#[derive(Clone, Copy)]
struct Side {
    a: DVec3,
    b: DVec3,
    /// Across the side within the drawing plane, and out of that plane.
    across: DVec3,
    up: DVec3,
}

impl Side {
    fn new(app: &App, s: &Start, b: DVec3) -> Option<Self> {
        let f = app.frame();
        let (a, b, n) = (f.world(s.from), f.world(b), f.normal(s.normal(app)));
        let d = (b - a).normalize_or_zero();
        if a.distance(b) < 1e-4 {
            return None;
        }
        // The plane has to contain the side; for one standing on it another plane is as good.
        let up = [n, DVec3::X, DVec3::Y].map(|n| n - d * n.dot(d)).into_iter().find(|n| n.length() > 0.1)?.normalize();
        Some(Self { a, b, across: up.cross(d), up })
    }
    fn width(&self, slope: f64) -> DVec3 {
        self.across * slope.cos() + self.up * slope.sin()
    }
    fn corners(&self, app: &App, width: f64, slope: f64) -> [DVec3; 4] {
        let (f, w) = (app.frame(), self.width(slope) * width);
        [self.a, self.b, self.b + w, self.a + w].map(|p| f.local(p))
    }
}

impl RotatedRect {
    /// Width and slope of the rectangle towards the pointer.
    fn aim(&self, app: &App, s: &Side, e: &Pointer) -> (f64, f64) {
        let (f, d) = (app.frame(), (s.b - s.a).normalize());
        let level = Plane::new(f.local(s.a), f.local_normal(s.up));
        let upright = Plane::new(f.local(s.b), f.local_normal(d));
        // Seen along the side, the slope follows the pointer; otherwise it stays level.
        let p = if on_point(e) {
            e.snap.p
        } else if app.ray(e.pos).d.dot(d).abs() > 0.15 {
            app.on_plane(e.pos, &upright).unwrap_or(e.snap.p)
        } else {
            app.on_plane(e.pos, &level).unwrap_or(e.snap.p)
        };
        let off = f.world(p) - s.b;
        let off = off - d * off.dot(d);
        if e.mods.shift {
            return (off.dot(s.width(self.slope)), self.slope);
        }
        let slope = off.dot(s.up).atan2(off.dot(s.across));
        let step = 15f64.to_radians();
        let round = (slope / step).round() * step;
        let w = off.dot(s.width(round));
        // Every 15 degrees the slope is held.
        let close = app.project(f.local(s.b + s.width(round) * w)).zip(app.project(p));
        if !on_point(e) && close.is_some_and(|(a, b)| a.distance(b) < NEAR) { (w, round) } else { (off.length(), slope) }
    }
    fn finish(&mut self, app: &mut App, s: Side, width: f64, slope: f64) -> bool {
        let done = finish(app, &s.corners(app, width, slope), Outline::Lines);
        if done {
            self.last = Some((s, width, slope));
            self.start = None;
            self.side = None;
        }
        done
    }
    /// `2` or `2;30`: a width, and an angle to the drawing plane.
    fn parse(app: &App, text: &str, slope: f64) -> Option<(f64, f64)> {
        match text.split_once([';', 'x', '*']) {
            Some((w, a)) => Some((app.unit.parse(w)?, parse_angle(a)?)),
            None => Some((app.unit.parse(text)?, slope)),
        }
    }
}

impl Tool for RotatedRect {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.start.is_some(), self.side.is_some()) {
            (false, _) => ("Kenarın başlangıcını tıkla", "Click the start of a side"),
            (_, false) => (
                "Kenarın bitişini tıkla ya da uzunluk yaz + Enter · Ok tuşları: düzlemi çevir",
                "Click the end of the side or type a length + Enter · Arrows: turn the plane",
            ),
            _ => (
                "Genişliği ve eğimi göster ya da 2;30 yaz + Enter · Shift: eğimi koru",
                "Set width and slope or type 2;30 + Enter · Shift: keep the slope",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match (self.start, self.side) {
            (_, Some(s)) => {
                let (w, slope) = self.aim(app, &s, e);
                self.finish(app, s, w, slope);
            }
            (Some(s), None) => self.side = Side::new(app, &s, s.aimed(app, e)),
            (None, None) => self.start = Some(Start::new(app, e)),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let Some(s) = self.side {
            self.slope = self.aim(app, &s, e).1;
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if let Some(s) = self.side {
            let slope = self.aim(app, &s, e).1;
            return Self::parse(app, text, slope).is_some_and(|(w, a)| self.finish(app, s, w, a));
        }
        let Some((s, len)) = self.start.zip(app.unit.parse(text)) else { return false };
        let by = app.frame().along(s.aimed(app, e) - s.from, len);
        self.side = by.and_then(|d| Side::new(app, &s, s.from + d));
        self.side.is_some()
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((s, _, slope)) = self.last else { return false };
        Self::parse(app, text, slope).is_some_and(|(w, a)| self.finish(app, s, w, a))
    }
    fn cancel(&mut self, _: &mut App) {
        self.start = None;
        self.side = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Boyutlar", "Dimensions")
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(s) = self.side {
            let (w, slope) = self.aim(app, &s, e);
            let c = s.corners(app, w, slope);
            outline(app, p, &c);
            app.seg(p, c[1], c[2], Stroke::new(2.2, axis_color(c[1], c[2]).unwrap_or(PREVIEW)));
            // The level it is measured from.
            let level = s.corners(app, w.abs(), 0.0);
            app.seg(p, level[1], level[2], Stroke::new(1.0, Color32::GRAY));
            app.measured(p, e, &format!("{} · {}", app.unit.fmt(w.abs()), app.unit.angle(slope)));
        } else if let Some(s) = self.start {
            let b = s.aimed(app, e);
            app.seg(p, s.from, b, Stroke::new(2.0, axis_color(s.from, b).unwrap_or(PREVIEW)));
            app.measured(p, e, &app.unit.fmt(app.dist(s.from, b)));
        }
        app.mark_snap(p, e);
    }
}
