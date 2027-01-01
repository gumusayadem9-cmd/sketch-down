//! Circles, drawn as polygons whose edges are marked as a curve, and plain polygons.

use super::shape::{Outline, Start, axis_color, finish, outline, parse_segments};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Snapping;
use crate::geom::Basis;
use eframe::egui::{Color32, Key, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Daire",
    en: "Circle",
    key: Some(Key::C),
    icon: |i| {
        i.disc(12., 12., 8.);
        i.accent(&[(12., 12.), (20., 12.)]);
    },
    make: || Box::new(Circle { start: None, round: true, sides: 24, outside: false, last: None }),
};

pub static POLYGON: ToolInfo = ToolInfo {
    tr: "Çokgen",
    en: "Polygon",
    key: None,
    icon: |i| {
        i.fill(&[(20., 12.), (16., 19.), (8., 19.), (4., 12.), (8., 5.), (16., 5.)]);
        i.accent(&[(12., 12.), (20., 12.)]);
    },
    make: || Box::new(Circle { start: None, round: false, sides: 6, outside: false, last: None }),
};

struct Circle {
    start: Option<Start>,
    /// A circle rather than a polygon.
    round: bool,
    sides: usize,
    /// The radius goes to the middle of the sides instead of the corners.
    outside: bool,
    last: Option<Drawn>,
}

/// The circle drawn last.
#[derive(Clone, Copy)]
struct Drawn {
    centre: DVec3,
    n: DVec3,
    rim: DVec3,
    outside: bool,
}

impl Circle {
    fn towards(&self, app: &App, s: &Start, e: &Pointer) -> Drawn {
        Drawn { centre: s.from, n: s.normal(app), rim: s.aimed(app, e), outside: self.outside }
    }
    /// Computed in the world, so that it is round there even inside a stretched group.
    fn points(&self, app: &App, d: &Drawn) -> Vec<DVec3> {
        let f = app.frame();
        let c = f.world(d.centre);
        let half = std::f64::consts::PI / self.sides as f64;
        let (turn, grow) = if d.outside { (0.5, 1.0 / half.cos()) } else { (0.0, 1.0) };
        let x = (f.world(d.rim) - c) * grow;
        let y = f.normal(d.n).cross(x);
        (0..self.sides)
            .map(|i| {
                let (sin, cos) = ((i as f64 + turn) * 2.0 * half).sin_cos();
                f.local(c + x * cos + y * sin)
            })
            .collect()
    }
    fn finish(&mut self, app: &mut App, d: Drawn) -> bool {
        self.start = None;
        let done = finish(app, &self.points(app, &d), if self.round { Outline::Curve } else { Outline::Polygon });
        if done {
            self.last = Some(d);
        }
        done
    }
    /// `36s`: None when the text is something else, false when the number is out of range.
    fn set_sides(&mut self, text: &str) -> Option<bool> {
        let k = parse_segments(text, 3)?;
        self.sides = k.unwrap_or(self.sides);
        Some(k.is_some())
    }
}

impl Tool for Circle {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.start.is_some(), self.round, self.outside) {
            (false, true, _) => (
                "Merkezi tıkla · 36 + Enter ya da Ctrl +/−: kenar sayısı",
                "Click the centre · 36 + Enter or Ctrl +/−: segments",
            ),
            (false, false, false) => (
                "Merkezi tıkla · 8 + Enter ya da Ctrl +/−: kenar sayısı · Ctrl: dıştan teğet",
                "Click the centre · 8 + Enter or Ctrl +/−: sides · Ctrl: circumscribed",
            ),
            (false, false, true) => (
                "Merkezi tıkla · 8 + Enter ya da Ctrl +/−: kenar sayısı · Ctrl: içten",
                "Click the centre · 8 + Enter or Ctrl +/−: sides · Ctrl: inscribed",
            ),
            (true, ..) => (
                "Yarıçapı göster ya da yaz + Enter · 8s: kenar sayısı · Ok tuşları: düzlemi çevir",
                "Set the radius or type it + Enter · 8s: segments · Arrows: turn the plane",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.start {
            Some(s) => {
                let d = self.towards(app, &s, e);
                self.finish(app, d);
            }
            None => self.start = Some(Start::new(app, e)),
        }
    }
    /// A radius, or `36s` for the number of segments; before the first click plain `36` will do.
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if let Some(ok) = self.set_sides(text) {
            return ok;
        }
        if self.start.is_none() {
            return self.set_sides(&format!("{text}s")).unwrap_or(false);
        }
        let Some((s, r)) = self.start.zip(app.unit.parse(text).filter(|r| *r > 0.0)) else { return false };
        let (f, now) = (app.frame(), self.towards(app, &s, e));
        let d = f.along(now.rim - s.from, r).or_else(|| f.along(Basis::new(s.from, now.n).u, r));
        d.is_some_and(|d| self.finish(app, Drawn { rim: s.from + d, ..now }))
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some(last) = self.last else { return false };
        match self.set_sides(text) {
            Some(ok) => ok && self.finish(app, last),
            None => {
                let r = app.unit.parse(text).filter(|r| *r > 0.0);
                let d = r.and_then(|r| app.frame().along(last.rim - last.centre, r));
                d.is_some_and(|d| self.finish(app, Drawn { rim: last.centre + d, ..last }))
            }
        }
    }
    fn chosen(&mut self, _: &mut App) {
        self.outside = false;
    }
    fn ctrl(&mut self, _: &mut App) {
        self.outside = !self.outside && !self.round;
    }
    fn segments(&mut self, by: i32) -> Option<usize> {
        self.sides = self.sides.saturating_add_signed(by as isize).clamp(3, 360);
        Some(self.sides)
    }
    fn cancel(&mut self, _: &mut App) {
        self.start = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        if self.busy() { ("Yarıçap", "Radius") } else { ("Kenar", "Sides") }
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(s) = self.start {
            let d = self.towards(app, &s, e);
            outline(app, p, &self.points(app, &d));
            app.seg(p, s.from, d.rim, Stroke::new(1.0, axis_color(s.from, d.rim).unwrap_or(Color32::GRAY)));
            app.measured(p, e, &format!("r {} · {}", app.unit.fmt(app.dist(s.from, d.rim)), self.sides));
        }
        app.mark_snap(p, e);
    }
}
