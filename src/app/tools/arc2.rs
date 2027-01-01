//! Arcs by their two ends and a bulge; also rounds corners.

use super::shape::{Arc, NEAR, Start, axis_color, finish_open, near, on_point, parse_radius, parse_segments, polyline};
use super::{Pointer, Tool, ToolInfo};
use crate::app::marks::CYAN;
use crate::app::snap::{AXES, Kind, Snapping, closest};
use crate::app::{App, PREVIEW};
use crate::geom::{EPS, Plane};
use eframe::egui::{Color32, Key, Painter, Stroke};
use glam::{DQuat, DVec3};
use std::f64::consts::PI;

pub static INFO: ToolInfo = ToolInfo {
    tr: "2 noktalı yay",
    en: "2-point arc",
    key: Some(Key::A),
    icon: |i| {
        let pts: Vec<_> = (0..=10).map(|k| (k as f32 / 10. * std::f32::consts::PI).sin_cos()).collect();
        i.line(&pts.iter().map(|(s, c)| (12. - 8. * c, 17. - 10. * s)).collect::<Vec<_>>());
        i.accent(&[(12., 17.), (12., 7.)]);
        i.dot(4., 17., 2.2);
        i.dot(20., 17., 2.2);
    },
    make: || Box::new(Arc2 { state: State::Idle, segs: 12, chain: false, last: None, radius: None }),
};

const MAGENTA: Color32 = Color32::from_rgb(215, 0, 200);

struct Arc2 {
    state: State,
    segs: usize,
    /// Every arc continues the previous one, tangent to it.
    chain: bool,
    last: Option<Shape>,
    /// Radius of the last rounding, for rounding other corners by a double click.
    radius: Option<f64>,
}

#[derive(Clone)]
enum State {
    Idle,
    /// The start has been clicked.
    Chord { start: Start, tangents: Vec<DVec3> },
    /// So has the end; what is left is the bulge.
    Bulge { start: Start, tangents: Vec<DVec3>, end: DVec3, again: bool },
}

/// Two edges meeting at a corner; directions and lengths in the world.
#[derive(Clone, Copy)]
struct Corner {
    /// In the active model.
    v: DVec3,
    at: DVec3,
    dirs: [DVec3; 2],
    lens: [f64; 2],
}

impl Corner {
    fn between(app: &App, v: DVec3, ends: [DVec3; 2]) -> Option<Self> {
        let f = app.frame();
        let at = f.world(v);
        let legs = ends.map(|p| f.world(p) - at);
        let dirs = legs.map(|d| d.normalize_or_zero());
        (dirs[0].cross(dirs[1]).length() > 1e-3).then(|| Self { v, at, dirs, lens: legs.map(|d| d.length()) })
    }
    /// Half the angle between the edges.
    fn half(&self) -> f64 {
        self.dirs[0].angle_between(self.dirs[1]) * 0.5
    }
    /// The arc tangent to both edges at distance `d` from the corner.
    fn round(&self, d: f64) -> Shape {
        let [a, b] = self.dirs.map(|u| self.at + u * d);
        let n = self.dirs[0].cross(self.dirs[1]).normalize();
        let half = self.half();
        let centre = self.at + (self.dirs[0] + self.dirs[1]).normalize() * (d / half.cos());
        let mut arc = Arc { centre, from: a, n, sweep: 0.0 };
        arc.sweep = arc.angle(b).signum() * (PI - 2.0 * half);
        Shape { arc, look: Look::Round(*self) }
    }
    fn with_radius(&self, r: f64) -> Option<Shape> {
        let d = r / self.half().tan();
        (d <= self.lens[0].min(self.lens[1]) + EPS).then(|| self.round(d))
    }
}

#[derive(Clone, Copy)]
struct Shape {
    arc: Arc,
    look: Look,
}

#[derive(Clone, Copy)]
enum Look {
    Plain,
    HalfCircle,
    Tangent,
    /// Tangent to both edges of a corner.
    Round(Corner),
}

impl Look {
    fn color(self) -> Color32 {
        match self {
            Look::Plain | Look::HalfCircle => PREVIEW,
            Look::Tangent => CYAN,
            Look::Round(_) => MAGENTA,
        }
    }
    fn name(self, app: &App) -> &'static str {
        match self {
            Look::Plain => "",
            Look::HalfCircle => app.t(" · Yarım daire", " · Half circle"),
            Look::Tangent => app.t(" · Teğet", " · Tangent"),
            Look::Round(_) => app.t(" · Köşe yuvarlatma: çift tıkla", " · Fillet: double-click"),
        }
    }
}

/// Directions in which edges and curves ending at a point would go on, in the world.
fn tangents(app: &App, p: DVec3) -> Vec<DVec3> {
    let (m, f) = (&app.doc.model, app.frame());
    let Some(v) = m.verts().find(|x| x.1.distance(p) < EPS).map(|x| x.0) else { return vec![] };
    let next = |v: u32| m.edges().filter(move |(_, e)| e.a == v || e.b == v).map(move |(_, e)| (e.a ^ e.b ^ v, e.curve));
    let dir = |a: u32, b: u32| (f.world(m.v(b)) - f.world(m.v(a))).normalize_or_zero();
    next(v)
        .map(|(w, curve)| {
            let d = dir(w, v);
            let before = next(w).find(|x| curve && x.1 && x.0 != v).map(|x| dir(x.0, w));
            match before {
                // The curve behind the segments has turned half a corner further.
                Some(c) if c.cross(d).length() > 1e-9 => {
                    DQuat::from_axis_angle(c.cross(d).normalize(), c.angle_between(d) * 0.5) * d
                }
                _ => d,
            }
        })
        .collect()
}

/// Bulge of an arc from `a` to `b` leaving in direction `t`, and the direction it rises in.
fn tangent_rise(a: DVec3, b: DVec3, t: DVec3) -> Option<DVec3> {
    let c = (b - a).normalize_or_zero();
    let turn = t.angle_between(c);
    let up = (t - c * t.dot(c)).normalize_or_zero();
    // Next to nothing would be a line, next to a full turn a circle of endless size.
    (turn > 0.01 && turn < 2.8 && up != DVec3::ZERO).then(|| up * (a.distance(b) * 0.5 * (turn * 0.5).tan()))
}

impl Arc2 {
    /// Corners at the ends of the edges that hold `a`, which lies on their first leg.
    fn corners(app: &App, a: DVec3) -> Vec<Corner> {
        let m = &app.doc.model;
        let hard = || m.edges().filter(|(_, e)| !e.curve && e.visible());
        let holds = |p: DVec3, q: DVec3| {
            let t = (a - p).dot(q - p) / (q - p).length_squared();
            t > 0.0 && t < 1.0 + 1e-9 && (p + (q - p) * t).distance(a) < 2.0 * EPS
        };
        let mut out = vec![];
        for (i, e) in hard() {
            for (v, w) in [(e.a, e.b), (e.b, e.a)] {
                if holds(m.v(v), m.v(w)) {
                    let others = hard().filter(|(j, x)| *j != i && (x.a == v || x.b == v));
                    out.extend(others.filter_map(|(_, x)| Corner::between(app, m.v(v), [m.v(w), m.v(x.a ^ x.b ^ v)])));
                }
            }
        }
        out
    }
    /// Those whose other leg passes near the pointer.
    fn corners_to(app: &App, a: DVec3, e: &Pointer) -> Vec<Corner> {
        let mut c = Self::corners(app, a);
        c.retain(|c| {
            let line = app.camera.project_seg(c.at, c.at + c.dirs[1] * c.lens[1], app.rect);
            line.is_some_and(|[p, q]| closest(e.pos, p, q).distance(e.pos) < NEAR + 3.0)
        });
        c
    }
    /// The rounding that would result from ending at the pointer, if it is far enough
    /// along the second edge.
    fn rounding(&self, app: &App, a: DVec3, e: &Pointer) -> Option<Shape> {
        let f = app.frame();
        let d = |c: &Corner| f.world(a).distance(c.at);
        Self::corners_to(app, a, e)
            .into_iter()
            .filter(|c| d(c) <= c.lens[1] + EPS)
            .map(|c| c.round(d(&c)))
            .find(|s| near(app, f.local(s.arc.end()), e, NEAR + 5.0))
    }
    /// The end the pointer proposes.
    fn end(&self, app: &App, s: &Start, e: &Pointer) -> DVec3 {
        if (on_point(e) || matches!(e.snap.kind, Kind::Face)) && app.lock_normal().is_none() { e.snap.p } else { s.aimed(app, e) }
    }
    /// The arc that suggests itself between two points, before any bulge has been shown.
    fn proposed(&self, app: &App, s: &Start, tangents: &[DVec3], b: DVec3, e: &Pointer) -> Option<Shape> {
        if let Some(r) = self.rounding(app, s.from, e) {
            return Some(r);
        }
        let f = app.frame();
        let (a, b) = (f.world(s.from), f.world(b));
        let n = f.normal(s.normal(app));
        // The straightest continuation, within the drawing plane if there is a choice.
        let best = tangents
            .iter()
            .filter(|t| app.lock_normal().is_none() || t.dot(n).abs() < 1e-6)
            .filter_map(|t| Some((t.dot((b - a).normalize_or_zero()), tangent_rise(a, b, *t)?)))
            .max_by(|x, y| x.0.total_cmp(&y.0))?;
        let up = best.1;
        let n = (b - a).cross(up).normalize();
        Some(Shape { arc: Arc::over(a, b, n, up.length()), look: Look::Tangent })
    }
    /// Normal of the plane the arc bulges in, in the world.
    fn plane(&self, app: &App, s: &Start, b: DVec3, e: &Pointer) -> DVec3 {
        let f = app.frame();
        let c = b - s.from;
        let within = |n: DVec3| c.dot(n).abs() < EPS;
        if let Some(n) = app.lock_normal().filter(|n| within(*n)) {
            return f.normal(n);
        }
        let through = c.cross(e.snap.p - s.from);
        if on_point(e) && app.lock_normal().is_none() && through.length() > 1e-6 * c.length_squared() {
            return f.normal(through.normalize());
        }
        let n = s.normal(app);
        if within(n) {
            return f.normal(n);
        }
        let view = f.local_normal(app.camera.forward());
        let upright = AXES.into_iter().filter(|a| within(*a)).max_by(|a, b| a.dot(view).abs().total_cmp(&b.dot(view).abs()));
        let c = c.normalize();
        f.normal(upright.unwrap_or_else(|| (view - c * view.dot(c)).try_normalize().unwrap_or_else(|| c.any_orthonormal_vector())))
    }
    /// The arc bulging towards the pointer.
    fn bulging(&self, app: &App, s: &Start, tangents: &[DVec3], b: DVec3, e: &Pointer) -> Option<Shape> {
        if near(app, b, e, NEAR) {
            // The pointer has not left the end.
            return self.proposed(app, s, tangents, b, e);
        }
        let f = app.frame();
        let n = self.plane(app, s, b, e);
        let p = if on_point(e) { e.snap.p } else { app.on_plane(e.pos, &Plane::new(s.from, f.local_normal(n)))? };
        let (a, b, p) = (f.world(s.from), f.world(b), f.world(p));
        let (mid, half) = ((a + b) * 0.5, a.distance(b) * 0.5);
        let up = n.cross(b - a).normalize_or_zero();
        let h = (p - mid).dot(up);
        // Special bulges attract the pointer, whether it is right above the middle or not.
        let ends = tangents.iter().map(|t| (a, b, *t));
        let from_end = self::tangents(app, f.local(b)).into_iter().map(|t| (b, a, t));
        let mut marks: Vec<(f64, Look)> = ends
            .chain(from_end)
            .filter(|x| x.2.dot(n).abs() < 1e-6)
            .filter_map(|(a, b, t)| Some((tangent_rise(a, b, t)?.dot(up), Look::Tangent)))
            .collect();
        marks.extend(Self::corners(app, s.from).into_iter().filter_map(|c| {
            let d = a.distance(c.at);
            let meets = d <= c.lens[1] + EPS && (c.at + c.dirs[1] * d).distance(b) < EPS;
            let rise = d * c.half().sin() * ((PI - 2.0 * c.half()) / 4.0).tan();
            (meets && c.dirs[0].cross(c.dirs[1]).normalize().dot(n).abs() > 1.0 - 1e-6)
                .then(|| (rise * (c.at - mid).dot(up).signum(), Look::Round(c)))
        }));
        marks.extend([(half, Look::HalfCircle), (-half, Look::HalfCircle)]);
        let gap = |k: f64| {
            let (x, y) = (app.project(f.local(p))?, app.project(f.local(p + up * (k - h)))?);
            Some(x.distance(y)).filter(|d| *d < NEAR)
        };
        let mark = marks.into_iter().filter_map(|m| Some((gap(m.0)?, m))).min_by(|x, y| x.0.total_cmp(&y.0));
        let (h, look) = mark.map_or((h, Look::Plain), |m| m.1);
        (h.abs() > 1e-5 * half).then(|| Shape { arc: Arc::over(a, b, n, h), look })
    }
    /// The corner of the face under the pointer nearest to the pointer.
    fn corner_near(&self, app: &App, e: &Pointer) -> Option<Corner> {
        let m = &app.doc.model;
        let away = |p: DVec3| app.project(p).map(|q| q.distance(e.pos)).filter(|d| *d < 40.0);
        let face = app.face_at(e.pos).and_then(|f| m.face(f));
        let ends = |l: &[u32], i: usize| [l[(i + 1) % l.len()], l[(i + l.len() - 1) % l.len()]].map(|v| m.v(v));
        face.into_iter()
            .flat_map(|f| &f.loops)
            .flat_map(|l| (0..l.len()).map(move |i| (m.v(l[i]), ends(l, i))))
            .filter_map(|(v, ends)| Some((away(v)?, Corner::between(app, v, ends)?)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }

    /// Draws the arc, cutting off the corner if asked to and if it rounds one.
    fn finish(&mut self, app: &mut App, s: Shape, cut: bool) -> bool {
        let f = app.frame();
        let mut pts = s.arc.points(&f, self.segs);
        if let (State::Bulge { start, end, .. }, Look::Plain | Look::HalfCircle | Look::Tangent) = (&self.state, s.look)
            && start.from.distance(pts[0]) < EPS
            && end.distance(pts[self.segs]) < EPS
        {
            // Exactly the points that were clicked.
            (pts[0], pts[self.segs]) = (start.from, *end);
        }
        let mut look = s.look;
        let done = match s.look {
            Look::Round(c) if cut => {
                app.lock = None;
                app.edit_doc(|d| d.model.round_corner(c.v, &pts));
                app.offer_retype();
                self.radius = Some(s.arc.radius());
                true
            }
            _ => {
                look = if cut { s.look } else { Look::Plain };
                finish_open(app, &pts, &[])
            }
        };
        if !done {
            return false;
        }
        self.last = Some(Shape { look, ..s });
        let go_on = self.chain && !matches!(look, Look::Round(_));
        self.state = if go_on {
            let start = Start::at(pts[self.segs], f.local_normal(s.arc.n));
            State::Chord { start, tangents: vec![s.arc.leaving()] }
        } else {
            State::Idle
        };
        true
    }
    /// The same ends with another bulge or radius, or another number of segments.
    fn change(&mut self, app: &mut App, s: Shape, text: &str) -> bool {
        if let Some(k) = parse_segments(text, 2).or_else(|| s.arc.parse_share(text).map(Some)) {
            let old = self.segs;
            let done = k.is_some_and(|k| {
                self.segs = k;
                self.finish(app, s, true)
            });
            if !done {
                self.segs = old;
            }
            return done;
        }
        if let Look::Round(c) = s.look {
            // The size of a rounding is its radius, with or without the letter.
            let r = parse_radius(app, text).or_else(|| app.unit.parse(text).filter(|r| *r > 0.0));
            return r.and_then(|r| c.with_radius(r)).is_some_and(|s| self.finish(app, s, true));
        }
        let (a, b, arc) = (s.arc.from, s.arc.end(), s.arc);
        let half = a.distance(b) * 0.5;
        let up = (arc.n.cross(b - a) * -arc.sweep.signum()).normalize_or_zero();
        let h = if let Some(r) = parse_radius(app, text) {
            if r < half - 1e-9 {
                return false;
            }
            let rest = (r * r - half * half).max(0.0).sqrt();
            if arc.sweep.abs() > PI + 1e-9 { r + rest } else { r - rest }
        } else {
            let Some(h) = app.unit.parse(text).filter(|h| h.abs() > 1e-6) else { return false };
            h
        };
        let n = (b - a).cross(up).normalize_or_zero();
        self.finish(app, Shape { arc: Arc::over(a, b, n, h), look: Look::Plain }, true)
    }
}

impl Tool for Arc2 {
    fn hint(&self) -> (&'static str, &'static str) {
        match (&self.state, self.chain) {
            (State::Idle, _) => (
                "Başlangıcı tıkla · 24s + Enter ya da Ctrl +/−: kenar sayısı · Alt: teğet zincir",
                "Click the start · 24s + Enter or Ctrl +/−: segments · Alt: tangent chain",
            ),
            (State::Chord { .. }, false) => (
                "Bitişi tıkla ya da uzunluk yaz + Enter · Köşe yuvarlatmak için komşu kenara git, çift tıkla",
                "Click the end or type a length + Enter · To round a corner go to the next edge and double-click",
            ),
            (State::Chord { .. }, true) => (
                "Teğet yayın bitişini tıkla · Alt: teğet zinciri kapat · Esc: bitir",
                "Click the end of the tangent arc · Alt: no tangent chain · Esc: finish",
            ),
            (State::Bulge { .. }, _) => (
                "Kabarıklığı göster ya da yaz + Enter · 2r: yarıçap · 24s: kenar sayısı · Ok tuşları: düzlem",
                "Set the bulge or type it + Enter · 2r: radius · 24s: segments · Arrows: plane",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.state.clone() {
            State::Idle => {
                let start = Start::new(app, e);
                let tangents = if e.snap.kind == Kind::End { tangents(app, start.from) } else { vec![] };
                self.state = State::Chord { start, tangents };
            }
            State::Chord { start, tangents } => {
                let end = match self.rounding(app, start.from, e) {
                    Some(r) => app.frame().local(r.arc.end()),
                    None => self.end(app, &start, e),
                };
                if app.dist(start.from, end) < 1e-4 {
                    return;
                }
                let tangent = self.proposed(app, &start, &tangents, end, e).filter(|_| self.chain);
                self.state = State::Bulge { start, tangents, end, again: false };
                if let Some(s) = tangent {
                    self.finish(app, s, false);
                }
            }
            State::Bulge { start, tangents, end, .. } => {
                if near(app, end, e, NEAR) {
                    // Maybe a double click: the release will tell.
                    self.state = State::Bulge { start, tangents, end, again: true };
                } else if let Some(s) = self.bulging(app, &start, &tangents, end, e) {
                    self.finish(app, s, false);
                }
            }
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        match self.state.clone() {
            _ if e.dragged => {
                if self.busy() {
                    app.clear_input();
                    self.press(app, e);
                }
            }
            State::Bulge { start, tangents, end, again: true } => {
                self.state = State::Bulge { start, tangents: tangents.clone(), end, again: false };
                if let Some(s) = self.proposed(app, &start, &tangents, end, e) {
                    self.finish(app, s, e.clicks == 2);
                }
            }
            // A double click near a corner rounds it like the one before.
            State::Chord { .. } if e.clicks == 2 && !self.chain => {
                let s = self.radius.zip(self.corner_near(app, e)).and_then(|(r, c)| c.with_radius(r));
                if let Some(s) = s {
                    self.finish(app, s, true);
                }
            }
            _ => {}
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if let Some(k) = parse_segments(text, 2) {
            // An arc just drawn is meant while the next one has not left its start.
            let chained = matches!(&self.state, State::Chord { start, .. } if app.retypable && near(app, start.from, e, NEAR));
            if chained {
                return false;
            }
            self.segs = k.unwrap_or(self.segs);
            return k.is_some();
        }
        match self.state.clone() {
            State::Idle => false,
            State::Chord { start, tangents } => {
                if let Some(r) = parse_radius(app, text) {
                    let c = Self::corners_to(app, start.from, e).into_iter().find_map(|c| c.with_radius(r));
                    return c.is_some_and(|s| self.finish(app, s, true));
                }
                let len = app.unit.parse(text).filter(|l| *l > 0.0);
                let by = len.and_then(|l| app.frame().along(self.end(app, &start, e) - start.from, l));
                let Some(by) = by else { return false };
                self.state = State::Bulge { start, tangents, end: start.from + by, again: false };
                true
            }
            State::Bulge { start, tangents, end, .. } => {
                let s = self.bulging(app, &start, &tangents, end, e).unwrap_or_else(|| {
                    // Without a direction from the pointer it rises to the left of the chord.
                    let f = app.frame();
                    let (a, b) = (f.world(start.from), f.world(end));
                    let n = self.plane(app, &start, end, e);
                    Shape { arc: Arc::over(a, b, n, a.distance(b) * 0.25), look: Look::Plain }
                });
                self.change(app, s, text)
            }
        }
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let state = std::mem::replace(&mut self.state, State::Idle);
        let done = self.last.is_some_and(|s| self.change(app, s, text));
        if !done {
            self.state = state;
        }
        done
    }
    fn chosen(&mut self, _: &mut App) {
        self.chain = false;
    }
    fn alt(&mut self, _: &mut App) {
        self.chain = !self.chain;
    }
    fn segments(&mut self, by: i32) -> Option<usize> {
        self.segs = self.segs.saturating_add_signed(by as isize).clamp(2, 360);
        Some(self.segs)
    }
    fn cancel(&mut self, _: &mut App) {
        self.state = State::Idle;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle => ("Kenar", "Segments"),
            State::Chord { .. } => ("Uzunluk", "Length"),
            State::Bulge { .. } => ("Kabarma", "Bulge"),
        }
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn snapping(&self) -> Snapping<'_> {
        let anchor = match &self.state {
            State::Idle => None,
            State::Chord { start, .. } | State::Bulge { start, .. } => Some(start.from),
        };
        Snapping { anchor, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let f = app.frame();
        let (start, end, shape) = match &self.state {
            State::Idle => return app.mark_snap(p, e),
            State::Chord { start, tangents } => {
                let end = self.end(app, start, e);
                (start, end, self.proposed(app, start, tangents, end, e))
            }
            State::Bulge { start, tangents, end, .. } => (start, *end, self.bulging(app, start, tangents, *end, e)),
        };
        let chord = matches!(self.state, State::Chord { .. });
        if chord {
            app.seg(p, start.from, end, Stroke::new(1.8, axis_color(start.from, end).unwrap_or(PREVIEW)));
        } else {
            app.seg(p, start.from, end, Stroke::new(1.0, Color32::GRAY));
        }
        let mut text = if chord { app.unit.fmt(app.dist(start.from, end)) } else { String::new() };
        if let Some(s) = shape {
            polyline(app, p, &s.arc.points(&f, self.segs), s.look.color());
            let r = app.unit.fmt(s.arc.radius());
            if chord {
                text += &format!(" · r {r}");
            } else {
                let rise = s.arc.radius() * (1.0 - (s.arc.sweep.abs() * 0.5).cos());
                text = format!("{} · r {r}", app.unit.fmt(rise));
            }
            text += s.look.name(app);
        }
        app.measured(p, e, &text);
        app.mark_snap(p, e);
    }
}
