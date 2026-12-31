//! Circles, drawn as polygons whose edges are marked as a curve.

use super::shape::{Start, finish, outline};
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
    make: || Box::new(Circle { start: None, sides: 24, last: None }),
};

struct Circle {
    start: Option<Start>,
    sides: usize,
    last: Option<Drawn>,
}

/// The circle drawn last.
#[derive(Clone, Copy)]
struct Drawn {
    centre: DVec3,
    n: DVec3,
    rim: DVec3,
}

impl Circle {
    /// Computed in the world, so that it is round there even inside a stretched group.
    fn points(&self, app: &App, d: &Drawn) -> Vec<DVec3> {
        let f = app.frame();
        let c = f.world(d.centre);
        let x = f.world(d.rim) - c;
        let y = f.normal(d.n).cross(x);
        (0..self.sides)
            .map(|i| {
                let (sin, cos) = (i as f64 / self.sides as f64 * std::f64::consts::TAU).sin_cos();
                f.local(c + x * cos + y * sin)
            })
            .collect()
    }
    fn finish(&mut self, app: &mut App, d: Drawn) -> bool {
        self.start = None;
        let done = finish(app, &self.points(app, &d), true);
        if done {
            self.last = Some(d);
        }
        done
    }
    /// `36s`: None when the text is something else, false when the number is out of range.
    fn set_sides(&mut self, text: &str) -> Option<bool> {
        let k = text.trim().strip_suffix('s')?.trim().parse().ok()?;
        let ok = (3..=360).contains(&k);
        if ok {
            self.sides = k;
        }
        Some(ok)
    }
}

impl Tool for Circle {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.start.is_none() {
            ("Merkezi tıkla · 36s + Enter: kenar sayısı", "Click the centre · 36s + Enter: segments")
        } else {
            (
                "Yarıçapı göster ya da yaz + Enter · Ok tuşları: düzlemi çevir",
                "Set the radius or type it + Enter · Arrows: turn the plane",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.start {
            Some(s) => {
                let d = Drawn { centre: s.from, n: s.normal(app), rim: s.to(app, e) };
                self.finish(app, d);
            }
            None => self.start = Some(Start::new(e)),
        }
    }
    /// A radius, or `36s` for the number of segments.
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if let Some(ok) = self.set_sides(text) {
            return ok;
        }
        let Some((s, r)) = self.start.zip(app.unit.parse(text).filter(|r| *r > 0.0)) else { return false };
        let (f, n) = (app.frame(), s.normal(app));
        let d = f.along(s.to(app, e) - s.from, r).or_else(|| f.along(Basis::new(s.from, n).u, r));
        d.is_some_and(|d| self.finish(app, Drawn { centre: s.from, n, rim: s.from + d }))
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
            let rim = s.to(app, e);
            outline(app, p, &self.points(app, &Drawn { centre: s.from, n: s.normal(app), rim }));
            app.seg(p, s.from, rim, Stroke::new(1.0, Color32::GRAY));
            app.tip(p, e, &format!("r {}", app.unit.fmt(app.dist(s.from, rim))));
        }
        app.mark_snap(p, e);
    }
}
