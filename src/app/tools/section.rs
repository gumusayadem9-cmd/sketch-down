//! Placing section planes.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::geom::Plane;
use crate::section::frame;
use eframe::egui::{Color32, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Kesit Düzlemi",
    en: "Section Plane",
    key: None,
    icon: |i| {
        // A plane standing in a block, of which the front is left out.
        i.fill(&[(9., 9.), (20., 9.), (20., 19.), (9., 19.)]);
        i.line(&[(5., 21.), (5., 7.), (14., 3.), (14., 17.), (5., 21.)]);
        i.line(&[(5., 7.), (2., 9.)]);
        i.line(&[(5., 21.), (2., 22.)]);
    },
    make: || Box::new(Cut),
};

struct Cut;

/// The plane that a click would make: on the face under the pointer, or as the arrows say.
fn plane(app: &App, e: &Pointer) -> (DVec3, DVec3) {
    let n = app.lock_normal().or(e.snap.n).unwrap_or_else(|| {
        // Over nothing, across the axis looked along most.
        let f = app.frame().local_normal(-app.camera.forward());
        if f.x.abs() > f.y.abs() { DVec3::X * f.x.signum() } else { DVec3::Y * f.y.signum() }
    });
    (e.snap.p, n)
}

impl Tool for Cut {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Kesit düzlemini koymak için tıkla · Ok tuşları: eksene dik · Shift: yönü tut",
            "Click to place the section plane · Arrows: square to an axis · Shift: keep the direction",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let (p, n) = plane(app, e);
        app.place_section(p, n);
        app.lock = None;
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let (at, n) = plane(app, e);
        let f = app.frame();
        let pl = Plane::new(f.world(at), f.normal(n));
        let around: Vec<DVec3> = app.bounds().into_iter().flat_map(crate::camera::corners).chain([f.world(at)]).collect();
        let c = frame(&pl, &around);
        let orange = Color32::from_rgb(255, 135, 0);
        let size = c[0].distance(c[2]) * 0.06;
        for i in 0..4 {
            for (a, b) in [(c[i], c[(i + 1) % 4]), (c[i], c[i] - pl.n * size)] {
                app.seg(p, f.local(a), f.local(b), Stroke::new(2.0, orange));
            }
        }
        app.mark_snap(p, e);
    }
}
