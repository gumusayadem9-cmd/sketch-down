//! Rectangles by two corners or typed sides.

use super::shape::{Start, finish, outline};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Snapping;
use crate::geom::Basis;
use eframe::egui::{Key, Painter};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Dikdörtgen",
    en: "Rectangle",
    key: Some(Key::R),
    icon: |i| {
        i.fill(&[(4., 7.), (20., 7.), (20., 17.), (4., 17.)]);
        i.dot(4., 17., 2.2);
        i.dot(20., 7., 2.2);
    },
    make: || Box::new(Rect::default()),
};

#[derive(Default)]
struct Rect {
    start: Option<Start>,
    /// First corner and sides of the rectangle drawn last.
    last: Option<(DVec3, [DVec3; 2])>,
}

impl Rect {
    fn finish(&mut self, app: &mut App, from: DVec3, sides: [DVec3; 2]) -> bool {
        self.last = Some((from, sides));
        finish(app, &corners(from, sides), false)
    }
    /// Gives the sides the typed lengths, keeping their directions.
    fn finish_typed(&mut self, app: &mut App, from: DVec3, [u, v]: [DVec3; 2], text: &str) -> bool {
        let (f, size) = (app.frame(), app.unit.parse_pair(text));
        let Some((Some(u), Some(v))) = size.map(|(w, h)| (f.along(u, w), f.along(v, h))) else { return false };
        self.finish(app, from, [u, v])
    }
}

/// The two sides leaving the first corner.
fn sides(app: &App, s: &Start, e: &Pointer) -> [DVec3; 2] {
    let (b, d) = (Basis::new(s.from, s.normal(app)), s.to(app, e) - s.from);
    [b.u * d.dot(b.u), b.v * d.dot(b.v)]
}
fn corners(o: DVec3, [u, v]: [DVec3; 2]) -> [DVec3; 4] {
    [o, o + u, o + u + v, o + v]
}

impl Tool for Rect {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.start.is_none() {
            ("İlk köşeyi tıkla", "Click the first corner")
        } else {
            (
                "Karşı köşeyi tıkla ya da 3;4 yaz + Enter · Ok tuşları: düzlemi çevir",
                "Click the opposite corner, or type 3;4 + Enter · Arrows: turn the plane",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.start.take() {
            Some(s) => {
                let sides = sides(app, &s, e);
                self.finish(app, s.from, sides);
            }
            None => self.start = Some(Start::new(e)),
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        let Some(s) = self.start else { return false };
        // Towards the pointer, or the positive side when it says nothing.
        let (b, now) = (Basis::new(s.from, s.normal(app)), sides(app, &s, e));
        let side = |axis: DVec3, now: DVec3| if now.dot(axis) < 0.0 { -axis } else { axis };
        let done = self.finish_typed(app, s.from, [side(b.u, now[0]), side(b.v, now[1])], text);
        if done {
            self.start = None;
        }
        done
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let last = self.last;
        let done = last.is_some_and(|(from, sides)| self.finish_typed(app, from, sides, text));
        if !done {
            self.last = last;
        }
        done
    }
    fn cancel(&mut self, _: &mut App) {
        self.start = None;
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(s) = self.start {
            let [u, v] = sides(app, &s, e);
            outline(app, p, &corners(s.from, [u, v]));
            let f = app.frame();
            app.tip(p, e, &format!("{} × {}", app.unit.fmt(f.len(u)), app.unit.fmt(f.len(v))));
        }
        app.mark_snap(p, e);
    }
}
