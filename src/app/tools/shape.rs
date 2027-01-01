//! What the drawing tools have in common.

use super::Pointer;
use crate::app::snap::{AXES, AXIS_COLORS, Kind};
use crate::app::{App, PREVIEW};
use crate::frame::Frame;
use crate::geom::{EPS, Plane, newell};
use eframe::egui::{Color32, Painter, Stroke};
use glam::{DQuat, DVec3};
use std::f64::consts::{PI, TAU};

/// How close, in points on the screen, the pointer has to be to a special size or direction.
pub const NEAR: f32 = 9.0;

/// Whether the pointer is on a point or an edge rather than on a surface or nothing.
pub fn on_point(e: &Pointer) -> bool {
    e.snap.kind.exact()
}

/// The first click of a shape.
#[derive(Clone, Copy)]
pub struct Start {
    pub from: DVec3,
    /// Normal of the surface clicked, or of a plane chosen by the view.
    n: DVec3,
}

impl Start {
    pub fn new(app: &App, e: &Pointer) -> Self {
        let n = e.snap.n.unwrap_or_else(|| {
            // Seen from the side the ground is no plane to draw on.
            let view = app.frame().local_normal(app.camera.forward());
            if view.z.abs() > 0.1 {
                DVec3::Z
            } else if view.x.abs() > view.y.abs() {
                DVec3::X
            } else {
                DVec3::Y
            }
        });
        Self { from: e.snap.p, n }
    }
    /// Goes on from a point in the plane with normal `n`.
    pub fn at(from: DVec3, n: DVec3) -> Self {
        Self { from, n }
    }
    /// Normal of the drawing plane; an arrow key turns it.
    pub fn normal(&self, app: &App) -> DVec3 {
        app.lock_normal().unwrap_or(self.n)
    }
    /// Like `normal`, but a point beside the plane chooses an upright one that contains it.
    pub fn normal_to(&self, app: &App, e: &Pointer) -> DVec3 {
        let (n, d) = (self.normal(app), e.snap.p - self.from);
        if app.lock_normal().is_some() || !on_point(e) || d.dot(n).abs() < EPS {
            return n;
        }
        AXES.into_iter().find(|a| d.dot(*a).abs() < EPS && (d - *a * d.dot(*a)).length() > EPS).unwrap_or(n)
    }
    /// The pointer's snap brought into the plane with normal `n`.
    pub fn to(&self, app: &App, e: &Pointer, n: DVec3) -> DVec3 {
        let pl = Plane::new(self.from, n);
        app.onto(e, &pl).unwrap_or_else(|| e.snap.p - pl.n * pl.dist(e.snap.p))
    }
    /// The same, drawn to the axes through the start when nothing else is there.
    pub fn aimed(&self, app: &App, e: &Pointer) -> DVec3 {
        let n = self.normal(app);
        let p = self.to(app, e, n);
        let guided = matches!(e.snap.kind, Kind::From(_) | Kind::Along(_)) && near(app, p, e, 1.0);
        if on_point(e) || guided {
            return p;
        }
        let mut along = AXES.into_iter().filter(|a| a.dot(n).abs() < 1e-9).map(|a| self.from + a * (p - self.from).dot(a));
        let p = along.find(|q| near(app, *q, e, NEAR)).unwrap_or(p);
        let (f, d) = (app.frame(), p - self.from);
        f.along(d, app.unit.round(f.len(d))).map_or(p, |d| self.from + d)
    }
}

/// Whether the pointer is within `r` points of `p` on the screen.
pub fn near(app: &App, p: DVec3, e: &Pointer, r: f32) -> bool {
    app.project(p).is_some_and(|q| q.distance(e.pos) < r)
}

/// A number of segments: `36s`. The inner value is missing when it is out of range.
pub fn parse_segments(text: &str, least: usize) -> Option<Option<usize>> {
    let k: usize = text.trim().strip_suffix('s')?.trim().parse().ok()?;
    Some((least..=360).contains(&k).then_some(k))
}
/// A radius: `2.5r`.
pub fn parse_radius(app: &App, text: &str) -> Option<f64> {
    app.unit.parse(text.trim().strip_suffix('r')?).filter(|r| *r > 0.0)
}
/// Degrees, returned in radians.
pub fn parse_angle(text: &str) -> Option<f64> {
    let v: f64 = text.trim().replace(',', ".").parse().ok()?;
    v.is_finite().then_some(v.to_radians())
}

/// What the edges around a shape are.
#[derive(Clone, Copy, PartialEq)]
pub enum Outline {
    Lines,
    /// One entity with sharp corners.
    Polygon,
    Curve,
}

/// Adds the shape to the model unless it is degenerate. Its size may be retyped.
pub fn finish(app: &mut App, pts: &[DVec3], kind: Outline) -> bool {
    app.lock = None;
    if newell(pts).length() < 1e-8 {
        return false;
    }
    let segs: Vec<_> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
    app.edit(|m| match kind {
        Outline::Polygon => m.draw_polygon(&segs),
        _ => m.draw(&segs, kind == Outline::Curve),
    });
    app.offer_retype();
    true
}

pub fn outline(app: &App, p: &Painter, pts: &[DVec3]) {
    polyline(app, p, pts, PREVIEW);
    if let [a, .., b] = pts {
        app.seg(p, *b, *a, Stroke::new(1.8, PREVIEW));
    }
}
pub fn polyline(app: &App, p: &Painter, pts: &[DVec3], c: Color32) {
    for w in pts.windows(2) {
        app.seg(p, w[0], w[1], Stroke::new(1.8, c));
    }
}
/// Colour of a line from `a` to `b`: an axis' own when it runs along one.
pub fn axis_color(a: DVec3, b: DVec3) -> Option<Color32> {
    let d = (b - a).normalize_or_zero();
    (0..3).find(|&i| d.dot(AXES[i]).abs() > 1.0 - 1e-9).map(|i| AXIS_COLORS[i])
}

/// Part of a circle, in the world, so that it is round there even inside a stretched group.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub centre: DVec3,
    pub from: DVec3,
    /// Unit normal that `sweep`, in radians, turns around.
    pub n: DVec3,
    pub sweep: f64,
}

impl Arc {
    /// Over the chord from `a` to `b`, rising by `h` towards `n × (b - a)`.
    pub fn over(a: DVec3, b: DVec3, n: DVec3, h: f64) -> Self {
        let c = a.distance(b);
        let up = n.cross(b - a).normalize_or_zero();
        let r = (c * c / 4.0 + h * h) / (2.0 * h);
        // Seen along `n`, rising to the left means turning clockwise.
        Self { centre: (a + b) * 0.5 + up * (h - r), from: a, n, sweep: -4.0 * (2.0 * h / c).atan() }
    }
    /// Through three points, `p` in the middle.
    pub fn through(a: DVec3, p: DVec3, b: DVec3) -> Option<Self> {
        let (u, v) = (p - a, b - a);
        let w = u.cross(v);
        if w.length() < 1e-9 || w.length() < 1e-6 * u.length() * v.length() {
            return None;
        }
        let centre = a + (w.cross(u) * v.length_squared() + v.cross(w) * u.length_squared()) / (2.0 * w.length_squared());
        let n = w.normalize();
        let mut arc = Self { centre, from: a, n, sweep: 0.0 };
        arc.sweep = arc.angle(b).rem_euclid(TAU);
        Some(arc)
    }
    /// Angle from the start to the direction of `p`, between -π and π.
    pub fn angle(&self, p: DVec3) -> f64 {
        let (x, d) = (self.from - self.centre, p - self.centre);
        self.n.cross(x).dot(d).atan2(x.dot(d))
    }
    pub fn radius(&self) -> f64 {
        self.from.distance(self.centre)
    }
    fn at(&self, angle: f64) -> DVec3 {
        self.centre + DQuat::from_axis_angle(self.n, angle) * (self.from - self.centre)
    }
    pub fn end(&self) -> DVec3 {
        self.at(self.sweep)
    }
    pub fn full(&self) -> bool {
        self.sweep.abs() > TAU - 1e-9
    }
    /// Direction in which it leaves its end.
    pub fn leaving(&self) -> DVec3 {
        (self.n.cross(self.end() - self.centre) * self.sweep.signum()).normalize_or_zero()
    }
    /// Corners in the coordinates of the active model.
    pub fn points(&self, f: &Frame, segs: usize) -> Vec<DVec3> {
        let mut v: Vec<DVec3> = (0..=segs).map(|i| f.local(self.at(self.sweep * i as f64 / segs as f64))).collect();
        if self.full() {
            v[segs] = v[0];
        }
        v
    }
    /// `36c`: as many segments as the whole circle would have.
    pub fn parse_share(&self, text: &str) -> Option<usize> {
        let k: f64 = text.trim().strip_suffix('c')?.trim().parse::<u32>().ok()?.into();
        ((3.0..=360.0).contains(&k)).then(|| ((k * self.sweep.abs() / TAU).round() as usize).max(2))
    }
}

/// Keeps an angle continuous while the pointer goes around, up to one full turn.
pub fn unwind(last: f64, now: f64) -> f64 {
    let a = last + (now - last + PI).rem_euclid(TAU) - PI;
    if a.abs() > TAU { a - TAU * a.signum() } else { a }
}

/// Draws an open curve and the straight lines belonging to it. Its size may be retyped.
pub fn finish_open(app: &mut App, curve: &[DVec3], lines: &[(DVec3, DVec3)]) -> bool {
    app.lock = None;
    let length: f64 = curve.windows(2).map(|w| app.dist(w[0], w[1])).sum();
    if length < 1e-4 {
        return false;
    }
    let segs: Vec<_> = curve.windows(2).map(|w| (w[0], w[1])).collect();
    app.edit(|m| {
        m.draw(&segs, true);
        if !lines.is_empty() {
            m.draw(lines, false);
        }
    });
    app.offer_retype();
    true
}
