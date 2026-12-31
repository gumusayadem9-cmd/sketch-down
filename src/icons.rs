//! Toolbar icons are drawn as vectors, so there are no image assets to ship.
//! Each tool draws its own with these helpers, on a 24 × 24 canvas.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

const ACCENT: Color32 = Color32::from_rgb(222, 74, 60);

pub struct Icon<'a> {
    p: &'a Painter,
    rect: Rect,
    fg: Color32,
}

impl<'a> Icon<'a> {
    pub fn new(p: &'a Painter, rect: Rect, fg: Color32) -> Self {
        Self { p, rect, fg }
    }
    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        let r = self.rect;
        pos2(r.left() + x / 24.0 * r.width(), r.top() + y / 24.0 * r.height())
    }
    fn k(&self) -> f32 {
        self.rect.width() / 24.0
    }
    fn stroke(&self) -> Stroke {
        Stroke::new(1.6 * self.k(), self.fg)
    }
    fn soft(&self) -> Color32 {
        self.fg.gamma_multiply(0.18)
    }
    pub fn line(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::line(pts.iter().map(|&q| self.at(q)).collect(), self.stroke()));
    }
    pub fn accent(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::line(pts.iter().map(|&q| self.at(q)).collect(), Stroke::new(1.8 * self.k(), ACCENT)));
    }
    /// Convex outline with a light filling.
    pub fn fill(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::convex_polygon(pts.iter().map(|&q| self.at(q)).collect(), self.soft(), self.stroke()));
    }
    pub fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at((x, y)), r * self.k(), ACCENT);
    }
    pub fn disc(&self, x: f32, y: f32, r: f32) {
        self.p.circle(self.at((x, y)), r * self.k(), self.soft(), self.stroke());
    }
    pub fn ring(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at((x, y)), r * self.k(), self.stroke());
    }
}
