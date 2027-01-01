//! Arcs and pies around a centre, and arcs through three points.

use super::shape::{
    Arc, Start, axis_color, finish_open, on_point, parse_angle, parse_radius, parse_segments, polyline,
    unwind,
};
use super::{Pointer, Tool, ToolInfo};
use crate::app::snap::Snapping;
use crate::app::{App, PREVIEW};
use crate::geom::Plane;
use crate::icons::Icon;
use eframe::egui::{Color32, Painter, Stroke};
use glam::DVec3;
use std::f64::consts::{FRAC_PI_2, TAU};

pub static CENTRE: ToolInfo = ToolInfo {
    tr: "Yay (merkezden)",
    en: "Arc (from centre)",
    key: None,
    icon: |i| {
        curve(i, 5., 19., 14.);
        i.accent(&[(19., 19.), (5., 19.), (5., 5.)]);
    },
    make: || Box::new(Arcs::new(Kind::Centre)),
};
pub static THREE: ToolInfo = ToolInfo {
    tr: "3 noktalı yay",
    en: "3-point arc",
    key: None,
    icon: |i| {
        curve(i, 4., 20., 15.);
        for (x, y) in [(4., 5.), (14.6, 9.4), (19., 20.)] {
            i.dot(x, y, 2.2);
        }
    },
    make: || Box::new(Arcs::new(Kind::Three)),
};
pub static PIE: ToolInfo = ToolInfo {
    tr: "Dilim",
    en: "Pie",
    key: None,
    icon: |i| {
        i.fill(&[(5., 19.), (5., 5.), (12., 6.9), (17.1, 12.), (19., 19.)]);
        i.dot(5., 19., 2.2);
    },
    make: || Box::new(Arcs::new(Kind::Pie)),
};

fn curve(i: &Icon, x: f32, y: f32, r: f32) {
    let pts: Vec<_> = (0..=8).map(|k| (k as f32 / 8. * std::f32::consts::FRAC_PI_2).sin_cos()).collect();
    i.line(&pts.iter().map(|(s, c)| (x + r * c, y - r * s)).collect::<Vec<_>>());
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Centre,
    Pie,
    Three,
}

struct Arcs {
    kind: Kind,
    segs: usize,
    start: Option<Start>,
    /// Second click: where the arc begins, or a point on its way.
    second: Option<DVec3>,
    /// How far the pointer has gone around the centre.
    sweep: f64,
    last: Option<Arc>,
}

impl Arcs {
    fn new(kind: Kind) -> Self {
        Self { kind, segs: 12, start: None, second: None, sweep: 0.0, last: None }
    }
    /// The arc that a last click here would make; `sweep` is the way gone so far.
    fn arc(&self, app: &App, s: &Start, b: DVec3, e: &Pointer) -> Option<Arc> {
        let f = app.frame();
        if self.kind == Kind::Three {
            let c = if on_point(e) { e.snap.p } else { app.on_plane(e.pos, &Plane::new(s.from, s.normal(app)))? };
            return Arc::through(f.world(s.from), f.world(b), f.world(c));
        }
        let n = s.normal(app);
        let mut arc = Arc { centre: f.world(s.from), from: f.world(b), n: f.normal(n), sweep: 0.0 };
        arc.sweep = unwind(self.sweep, arc.angle(f.world(s.to(app, e, n))));
        if !on_point(e) {
            // Quarter turns attract the pointer.
            let quarter = (arc.sweep / FRAC_PI_2).round() * FRAC_PI_2;
            if quarter != 0.0 && (arc.sweep - quarter).abs() < 0.05 {
                arc.sweep = quarter;
            }
        }
        Some(arc)
    }
    fn finish(&mut self, app: &mut App, arc: Arc) -> bool {
        let f = app.frame();
        let pts = arc.points(&f, self.segs);
        let c = f.local(arc.centre);
        let radii = [(c, pts[0]), (pts[self.segs], c)];
        let lines = if self.kind == Kind::Pie && !arc.full() { &radii[..] } else { &[] };
        let done = arc.sweep.abs() > 1e-6 && finish_open(app, &pts, lines);
        if done {
            self.last = Some(arc);
            self.start = None;
            self.second = None;
        }
        done
    }
    /// Another angle, radius or number of segments for an arc.
    fn change(&mut self, app: &mut App, arc: Arc, text: &str) -> bool {
        if let Some(k) = parse_segments(text, 2).or_else(|| arc.parse_share(text).map(Some)) {
            let old = self.segs;
            let done = k.is_some_and(|k| {
                self.segs = k;
                self.finish(app, arc)
            });
            if !done {
                self.segs = old;
            }
            return done;
        }
        if let Some(r) = parse_radius(app, text) {
            let k = r / arc.radius();
            let mut arc = arc;
            if self.kind == Kind::Three {
                arc.centre = arc.from + (arc.centre - arc.from) * k;
            } else {
                arc.from = arc.centre + (arc.from - arc.centre) * k;
            }
            return self.finish(app, arc);
        }
        let Some(a) = parse_angle(text).filter(|a| *a != 0.0 && a.abs() <= TAU + 1e-9) else { return false };
        let way = if arc.sweep < 0.0 { -1.0 } else { 1.0 };
        self.finish(app, Arc { sweep: a * way, ..arc })
    }
}

impl Tool for Arcs {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.kind, self.start.is_some(), self.second.is_some()) {
            (Kind::Three, false, _) => (
                "Yayın başlangıcını tıkla · 24s + Enter ya da Ctrl +/−: kenar sayısı",
                "Click the start of the arc · 24s + Enter or Ctrl +/−: segments",
            ),
            (Kind::Three, _, false) => (
                "Yayın geçeceği noktayı tıkla ya da mesafe yaz + Enter · Ok tuşları: düzlemi çevir",
                "Click a point the arc goes through or type a distance + Enter · Arrows: turn the plane",
            ),
            (_, false, _) => (
                "Merkezi tıkla · 24s + Enter ya da Ctrl +/−: kenar sayısı",
                "Click the centre · 24s + Enter or Ctrl +/−: segments",
            ),
            (_, _, false) => (
                "Yayın başlangıcını tıkla ya da yarıçap yaz + Enter · Ok tuşları: düzlemi çevir",
                "Click the start of the arc or type a radius + Enter · Arrows: turn the plane",
            ),
            _ => (
                "Bitişi tıkla ya da açı yaz + Enter · 2r: yarıçap · 24s: kenar sayısı",
                "Click the end or type an angle + Enter · 2r: radius · 24s: segments",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match (self.start, self.second) {
            (Some(s), Some(b)) => {
                if let Some(arc) = self.arc(app, &s, b, e) {
                    self.finish(app, arc);
                }
            }
            (Some(s), None) => {
                let b = if self.kind == Kind::Three && on_point(e) { e.snap.p } else { s.aimed(app, e) };
                if app.dist(s.from, b) > 1e-4 {
                    (self.second, self.sweep) = (Some(b), 0.0);
                }
            }
            (None, _) => self.start = Some(Start::new(app, e)),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let (Some(s), Some(b)) = (self.start, self.second) {
            self.sweep = self.arc(app, &s, b, e).map_or(0.0, |a| a.sweep);
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        match (self.start, self.second) {
            (Some(s), Some(b)) => {
                if let Some(k) = parse_segments(text, 2) {
                    self.segs = k.unwrap_or(self.segs);
                    return k.is_some();
                }
                self.arc(app, &s, b, e).is_some_and(|arc| self.change(app, arc, text))
            }
            (start, _) => {
                if let Some(k) = parse_segments(text, 2) {
                    self.segs = k.unwrap_or(self.segs);
                    return k.is_some();
                }
                let Some(s) = start else { return false };
                let len = app.unit.parse(text).filter(|l| *l > 0.0);
                let by = len.and_then(|l| app.frame().along(s.aimed(app, e) - s.from, l));
                self.sweep = 0.0;
                self.second = by.map(|d| s.from + d);
                by.is_some()
            }
        }
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        self.last.is_some_and(|arc| self.change(app, arc, text))
    }
    fn segments(&mut self, by: i32) -> Option<usize> {
        self.segs = self.segs.saturating_add_signed(by as isize).clamp(2, 360);
        Some(self.segs)
    }
    fn cancel(&mut self, _: &mut App) {
        self.start = None;
        self.second = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        match (self.start, self.second) {
            (None, _) => ("Kenar", "Segments"),
            (_, None) => ("Uzunluk", "Length"),
            _ => ("Açı", "Angle"),
        }
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let Some(s) = self.start else { return app.mark_snap(p, e) };
        let f = app.frame();
        let grey = Stroke::new(1.0, Color32::GRAY);
        match self.second {
            None => {
                let b = s.aimed(app, e);
                app.seg(p, s.from, b, Stroke::new(1.8, axis_color(s.from, b).unwrap_or(PREVIEW)));
                app.measured(p, e, &app.unit.fmt(app.dist(s.from, b)));
            }
            Some(b) => {
                if let Some(arc) = self.arc(app, &s, b, e) {
                    let pts = arc.points(&f, self.segs);
                    polyline(app, p, &pts, PREVIEW);
                    if self.kind != Kind::Three {
                        let c = f.local(arc.centre);
                        let edge = if self.kind == Kind::Pie { Stroke::new(1.8, PREVIEW) } else { grey };
                        app.seg(p, c, pts[0], edge);
                        app.seg(p, c, pts[self.segs], edge);
                    }
                    app.measured(p, e, &format!("{} · r {}", app.unit.angle(arc.sweep.abs()), app.unit.fmt(arc.radius())));
                } else {
                    app.seg(p, s.from, b, grey);
                }
            }
        }
        if let (Kind::Three, Some(q)) = (self.kind, self.second.and_then(|b| app.project(b))) {
            p.circle_filled(q, 3.0, PREVIEW);
        }
        app.mark_snap(p, e);
    }
}
