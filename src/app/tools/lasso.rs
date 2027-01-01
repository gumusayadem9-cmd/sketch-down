//! Selecting with a freely drawn outline, or one clicked corner by corner.

use super::select::{Region, region_select};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Pick;
use crate::geom::{area2, inside};
use eframe::egui::{Color32, CursorIcon, Painter, Pos2, Shape, Stroke, pos2, vec2};
use glam::DVec2;

/// Its shortcut, Shift+Space, is a command because tools only have plain keys.
pub static INFO: ToolInfo = ToolInfo {
    tr: "Kement",
    en: "Lasso",
    key: None,
    icon: |i| {
        i.line(&[(9., 16.), (5., 14.), (4., 10.), (7., 6.), (13., 5.), (19., 7.), (20., 11.), (17., 14.), (12., 15.5)]);
        i.ring(10.5, 17., 2.);
        i.accent(&[(10.5, 19.), (9., 22.)]);
    },
    make: || Box::new(Lasso::default()),
};

#[derive(Default)]
struct Lasso {
    pts: Vec<Pos2>,
    /// The button is down.
    drawing: bool,
}

fn at(p: Pos2) -> DVec2 {
    DVec2::new(p.x as f64, p.y as f64)
}

struct Outline(Vec<DVec2>);

impl Outline {
    fn crosses(&self, a: DVec2, b: DVec2) -> bool {
        let side = |o: DVec2, p: DVec2, q: DVec2| (p - o).perp_dot(q - o) > 0.0;
        let n = self.0.len();
        (0..n).any(|i| {
            let (c, d) = (self.0[i], self.0[(i + 1) % n]);
            side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
        })
    }
}

impl Region for Outline {
    fn points(&self) -> Vec<Pos2> {
        self.0.iter().step_by(self.0.len().div_ceil(8)).map(|p| pos2(p.x as f32, p.y as f32)).collect()
    }
    fn encloses(&self, [a, b]: [Pos2; 2]) -> bool {
        self.contains(a) && self.contains(b) && !self.crosses(at(a), at(b))
    }
    fn touches(&self, [a, b]: [Pos2; 2]) -> bool {
        self.contains(a) || self.contains(b) || self.crosses(at(a), at(b))
    }
}

impl Outline {
    fn contains(&self, p: Pos2) -> bool {
        inside(at(p), [&self.0[..]])
    }
}

/// Clockwise as seen on screen, where y points down.
fn clockwise(pts: &[Pos2]) -> bool {
    area2(&pts.iter().map(|p| at(*p)).collect::<Vec<_>>()) > 0.0
}

impl Lasso {
    fn finish(&mut self, app: &mut App, e: &Pointer) {
        let pts = std::mem::take(&mut self.pts);
        self.drawing = false;
        if pts.len() > 2 {
            let touching = clockwise(&pts);
            region_select(app, &Outline(pts.into_iter().map(at).collect()), !touching, Pick::of(e.mods));
        }
    }
}

impl Tool for Lasso {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Çevresini çiz ya da köşeleri tıkla, çift tıkla: bitir · Saat yönünde: değen, tersine: içinde kalan",
            "Draw around, or click corners and double-click to finish · Clockwise: touched, else: enclosed",
        )
    }
    fn press(&mut self, _: &mut App, e: &Pointer) {
        self.pts.push(e.pos);
        self.drawing = true;
    }
    fn moved(&mut self, _: &mut App, e: &Pointer) {
        if self.drawing && self.pts.last().is_some_and(|p| p.distance(e.pos) > 3.0) {
            self.pts.push(e.pos);
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        self.drawing = false;
        if e.dragged || e.clicks >= 2 {
            self.finish(app, e);
        }
    }
    fn cancel(&mut self, _: &mut App) {
        *self = Self::default();
    }
    fn busy(&self) -> bool {
        !self.pts.is_empty()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if !self.pts.is_empty() {
            let mut line = self.pts.clone();
            line.extend([e.pos, self.pts[0]]);
            let s = Stroke::new(1.2, Color32::from_rgb(40, 110, 230));
            // Dashed when touching is enough, as with the selection box.
            if clockwise(&line) { p.extend(Shape::dashed_line(&line, s, 6.0, 4.0)) } else { p.add(Shape::line(line, s)); }
        }
        let sign = Pick::of(e.mods).sign();
        if !sign.is_empty() {
            app.label(p, e.pos + vec2(14.0, 10.0), sign);
        }
    }
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Crosshair
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_encloses_and_touches() {
        // An L: the inner corner is outside.
        let l = [(0., 0.), (10., 0.), (10., 4.), (4., 4.), (4., 10.), (0., 10.)].map(|(x, y)| pos2(x, y));
        assert!(clockwise(&l));
        let o = Outline(l.into_iter().map(at).collect());
        assert!(o.encloses([pos2(1., 1.), pos2(9., 3.)]));
        // Both ends inside, but the way between them is not.
        let across = [pos2(9., 1.), pos2(1., 9.)];
        assert!(!o.encloses(across) && o.touches(across));
        assert!(o.touches([pos2(-5., 2.), pos2(20., 2.)]));
        assert!(!o.touches([pos2(6., 6.), pos2(12., 9.)]));
    }
}
