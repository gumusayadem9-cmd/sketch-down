//! Freehand curves.

use super::shape::{NEAR, Outline, Start, finish, finish_open, near, on_point, parse_segments, polyline};
use super::{Pointer, Tool, ToolInfo};
use crate::app::snap::{AXES, AXIS_COLORS, Snapping};
use crate::app::{App, PREVIEW};
use crate::geom::Plane;
use eframe::egui::{Painter, Pos2};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Serbest çizim",
    en: "Freehand",
    key: None,
    icon: |i| {
        i.line(&[(3., 15.), (4.5, 10.), (7.5, 8.), (10., 11.), (10., 16.), (12.5, 18.5), (16., 16.), (17., 10.), (21., 6.)]);
        i.dot(21., 6., 2.);
    },
    make: || Box::new(Freehand::default()),
};

#[derive(Default)]
struct Freehand {
    stroke: Option<Stroke>,
    last: Option<Drawn>,
}

/// While the button is down.
struct Stroke {
    start: Start,
    pts: Vec<DVec3>,
    at: Pos2,
}

/// The finished curve, from which any number of its points can be left out.
#[derive(Clone)]
struct Drawn {
    pts: Vec<DVec3>,
    closed: bool,
    /// Order in which points are dropped: the higher, the longer they stay.
    rank: Vec<usize>,
    segs: usize,
}

impl Drawn {
    fn new(pts: Vec<DVec3>, closed: bool, pixel: f64) -> Self {
        // Visvalingam: always drop the point that changes the shape least.
        let n = pts.len();
        let mut rank = vec![n; n];
        let mut left: Vec<usize> = (0..n).collect();
        let mut segs = None;
        while left.len() > 2 {
            let cost = |k: usize| {
                let [a, b, c] = [left[k - 1], left[k], left[k + 1]].map(|i| pts[i]);
                (b - a).cross(c - a).length()
            };
            let (k, c) = (1..left.len() - 1).map(|k| (k, cost(k))).min_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
            if segs.is_none() && c > pixel * pixel * 12.0 {
                segs = Some(left.len() - 1);
            }
            rank[left[k]] = n - left.len();
            left.remove(k);
        }
        let mut d = Self { pts, closed, rank, segs: 0 };
        d.segs = segs.unwrap_or(1).max(d.least());
        d
    }
    fn least(&self) -> usize {
        if self.closed { 3 } else { 1 }
    }
    fn most(&self) -> usize {
        self.pts.len() - 1
    }
    fn points(&self) -> Vec<DVec3> {
        // Both ends always stay.
        let from = self.most() - self.segs;
        self.pts.iter().zip(&self.rank).filter(|(_, r)| **r >= from).map(|x| *x.0).collect()
    }
}

impl Freehand {
    fn finish(&mut self, app: &mut App, d: Drawn) -> bool {
        let mut pts = d.points();
        let done = if d.closed {
            pts.pop();
            finish(app, &pts, Outline::Curve)
        } else {
            finish_open(app, &pts, &[])
        };
        if done {
            self.last = Some(d);
        }
        done
    }
}

impl Tool for Freehand {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.stroke.is_none() {
            (
                "Basılı tutup çiz · Ctrl +/−: son eğrinin kenar sayısı · Ok tuşları: düzlemi seç",
                "Press and draw · Ctrl +/−: segments of the last curve · Arrows: choose the plane",
            )
        } else {
            ("Bitirmek için bırak; başlangıçta bırakırsan kapanır", "Release to finish; at the start it closes")
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let start = Start::new(app, e);
        self.stroke = Some(Stroke { start, pts: vec![start.from], at: e.pos });
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(s) = &mut self.stroke else { return };
        let pl = Plane::new(s.start.from, s.start.normal(app));
        if e.pos.distance(s.at) >= 4.0
            && let Some(p) = app.on_plane(e.pos, &pl)
        {
            s.pts.push(p);
            s.at = e.pos;
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        let Some(mut s) = self.stroke.take() else { return };
        let n = s.start.normal(app);
        app.lock = None;
        let from = s.start.from;
        let closed = s.pts.len() > 5 && near(app, from, e, NEAR + 3.0);
        let end = if closed { from } else { s.start.to(app, e, n) };
        // The last samples are replaced by the exact end.
        while s.pts.len() > 1 && s.pts.last().is_some_and(|p| near(app, *p, e, if on_point(e) { NEAR } else { 3.0 })) {
            s.pts.pop();
        }
        s.pts.push(end);
        s.pts.dedup_by(|a, b| a.distance(*b) < 1e-4);
        // A closed curve ends where it began, which does not count as a drag.
        let enough = if closed { s.pts.len() > 3 } else { s.pts.len() > 1 && e.dragged };
        if !enough {
            return;
        }
        let f = app.frame();
        // World size of a pixel at the curve, in the group's units.
        let pixel = app.camera.eye.distance(f.world(end)) * 0.7 / app.rect.height().max(1.0) as f64;
        let pixel = f.along(end - from, pixel).map_or(pixel, |d| d.length());
        let d = Drawn::new(s.pts, closed, pixel);
        self.finish(app, d);
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let (Some(d), Some(Some(k))) = (self.last.clone(), parse_segments(text, 1)) else { return false };
        let segs = k.clamp(d.least(), d.most());
        self.finish(app, Drawn { segs, ..d })
    }
    fn segments(&mut self, by: i32) -> Option<usize> {
        let d = self.last.as_ref()?;
        // In bigger steps where single points would hardly be seen.
        let step = (d.segs as i32 / 12).max(1);
        Some(d.segs.saturating_add_signed((by * step) as isize).clamp(d.least(), d.most()))
    }
    fn cancel(&mut self, _: &mut App) {
        self.stroke = None;
        self.last = None;
    }
    fn busy(&self) -> bool {
        self.stroke.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.stroke.as_ref().map(|s| s.start.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(s) = &self.stroke {
            // The colour tells the plane by the axis across it.
            let n = s.start.normal(app);
            let c = (0..3).find(|&i| AXES[i].dot(n).abs() > 1.0 - 1e-9).map_or(PREVIEW, |i| AXIS_COLORS[i]);
            polyline(app, p, &s.pts, c);
        }
        app.mark_snap(p, e);
    }
}
