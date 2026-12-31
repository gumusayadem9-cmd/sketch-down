//! Tape measure.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Snapping;
use eframe::egui::{Color32, Key, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Ölç",
    en: "Measure",
    key: Some(Key::T),
    icon: |i| {
        i.fill(&[(3., 9.), (21., 9.), (21., 15.), (3., 15.)]);
        for x in [7., 11., 15.] {
            i.accent(&[(x, 9.), (x, 12.)]);
        }
    },
    make: || Box::new(Measure::default()),
};

#[derive(Default)]
struct Measure {
    from: Option<DVec3>,
    /// Stays visible until the next measurement or a cancel.
    result: Option<(DVec3, DVec3)>,
}

impl Tool for Measure {
    fn hint(&self) -> (&'static str, &'static str) {
        ("İki noktayı tıkla", "Click two points")
    }
    fn press(&mut self, _: &mut App, e: &Pointer) {
        match self.from.take() {
            Some(from) => self.result = Some((from, e.snap.p)),
            None => (self.from, self.result) = (Some(e.snap.p), None),
        }
    }
    fn cancel(&mut self, _: &mut App) {
        *self = Self::default();
    }
    fn busy(&self) -> bool {
        self.from.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.from, axes: true, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(from) = self.from {
            app.rubber_band(p, from, e);
        }
        app.mark_snap(p, e);
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if let Some((a, b)) = self.result {
            app.seg(p, a, b, Stroke::new(1.5, Color32::from_rgb(180, 40, 140)));
            if let Some(q) = app.project((a + b) * 0.5) {
                app.label(p, q, &app.unit.fmt(app.dist(a, b)));
            }
        }
    }
}
