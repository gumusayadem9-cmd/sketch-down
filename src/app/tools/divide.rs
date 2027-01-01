//! Cutting an edge into equal parts. Started from the context menu, for the selected edge.

use super::{Pointer, Tool, ToolInfo, select};
use crate::app::App;
use eframe::egui::{Color32, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Kenarı böl",
    en: "Divide",
    key: None,
    icon: |i| {
        i.line(&[(3., 18.), (21., 6.)]);
        i.accent(&[(7.5, 12.), (10.5, 16.)]);
        i.accent(&[(13.5, 8.), (16.5, 12.)]);
    },
    make: || Box::new(Divide::default()),
};

const MOST: usize = 100;
const RED: Color32 = Color32::from_rgb(210, 35, 42);

#[derive(Default)]
pub struct Divide {
    edge: Option<u32>,
    parts: usize,
    /// The edge cut last, for typing another number.
    last: Option<u32>,
}

impl Divide {
    pub fn of(edge: u32) -> Self {
        Self { edge: Some(edge), parts: 2, last: None }
    }
    fn ends(app: &App, edge: u32) -> Option<[DVec3; 2]> {
        app.doc.model.edge(edge).map(|e| [e.a, e.b].map(|v| app.doc.model.v(v)))
    }
    fn cut(&mut self, app: &mut App, edge: u32, parts: usize) {
        app.edit(|m| m.divide(edge, parts));
        self.last = Some(edge);
        app.offer_retype();
    }
}

fn number(text: &str) -> Option<usize> {
    text.trim().trim_end_matches(['s', 'S']).parse().ok().filter(|n| (2..=MOST).contains(n))
}

impl Tool for Divide {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Parça sayısı için kenar boyunca ilerle ve tıkla ya da sayı yaz",
            "Move along the edge for the number of parts and click, or type it",
        )
    }
    fn press(&mut self, app: &mut App, _: &Pointer) {
        match self.edge.take() {
            Some(e) => self.cut(app, e, self.parts),
            None => app.set_tool(&select::INFO),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        // The cut nearest to an end is where the pointer is.
        let Some([a, b]) = self.edge.and_then(|i| Self::ends(app, i)) else { return };
        let f = app.frame();
        let (a, b) = (f.world(a), f.world(b));
        let len = a.distance(b);
        let Some(s) = app.ray(e.pos).closest_on_line(a, (b - a) / len) else { return };
        let t = (s / len).clamp(0.0, 1.0);
        self.parts = ((1.0 / t.min(1.0 - t).max(0.001)).round() as usize).clamp(2, 20);
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some((e, n)) = self.edge.zip(number(text)) else { return false };
        self.edge = None;
        self.cut(app, e, n);
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((e, n)) = self.last.zip(number(text)) else { return false };
        self.cut(app, e, n);
        true
    }
    fn cancel(&mut self, _: &mut App) {
        self.edge = None;
    }
    fn busy(&self) -> bool {
        self.edge.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if self.edge.is_some() {
            app.measured(p, e, &format!("{} {}", self.parts, app.t("parça", "segments")));
        }
    }
    fn annotate(&self, app: &App, p: &Painter) {
        let Some([a, b]) = self.edge.and_then(|i| Self::ends(app, i)) else { return };
        app.seg(p, a, b, Stroke::new(2.0, RED));
        for i in 0..=self.parts {
            if let Some(q) = app.project(a.lerp(b, i as f64 / self.parts as f64)) {
                p.circle_filled(q, 3.5, RED);
            }
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Parça", "Segments")
    }
}
