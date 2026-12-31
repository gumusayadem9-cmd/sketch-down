//! What the tools that draw a closed shape on a plane have in common.

use super::Pointer;
use crate::app::snap::{AXES, Kind};
use crate::app::{App, PREVIEW};
use crate::geom::{Plane, newell};
use eframe::egui::{Painter, Stroke};
use glam::DVec3;

/// The first click of a shape.
#[derive(Clone, Copy)]
pub struct Start {
    pub from: DVec3,
    /// Normal of the surface clicked.
    n: DVec3,
}

impl Start {
    pub fn new(e: &Pointer) -> Self {
        Self { from: e.snap.p, n: e.snap.n.unwrap_or(DVec3::Z) }
    }
    /// Normal of the drawing plane; an arrow key turns it.
    pub fn normal(&self, app: &App) -> DVec3 {
        app.lock.map_or(self.n, |i| AXES[i])
    }
    /// The pointer's snap brought into the drawing plane.
    pub fn to(&self, app: &App, e: &Pointer) -> DVec3 {
        let pl = Plane::new(self.from, self.normal(app));
        let snapped = matches!(e.snap.kind, Kind::End | Kind::Mid | Kind::Edge);
        match app.on_plane(e.pos, &pl) {
            Some(p) if !snapped => p,
            _ => e.snap.p - pl.n * pl.dist(e.snap.p),
        }
    }
}

/// Adds the shape to the model unless it is degenerate. Its size may be retyped.
pub fn finish(app: &mut App, pts: &[DVec3], curve: bool) -> bool {
    app.lock = None;
    if newell(pts).length() < 1e-8 {
        return false;
    }
    let segs: Vec<_> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
    app.edit(|m| m.draw(&segs, curve));
    app.offer_retype();
    true
}

pub fn outline(app: &App, p: &Painter, pts: &[DVec3]) {
    for i in 0..pts.len() {
        app.seg(p, pts[i], pts[(i + 1) % pts.len()], Stroke::new(1.8, PREVIEW));
    }
}
