//! What the inference remembers, and the lines and planes it offers or is locked to.
//!
//! Resting on a point, edge or face for a moment makes it a reference: points can then be
//! lined up with, edges run parallel or square to, and circles show their centre.

use super::App;
use super::snap::{AXES, Kind, Rel, Snap, Snapping, Via};
use super::tools::Pointer;
use crate::frame::Frame;
use crate::geom::{EPS, Plane, segment_cross};
use glam::DVec3;

/// Seconds the pointer has to rest on something to make it a reference.
const DWELL: f64 = 0.25;

/// Something to refer to, in the world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Thing {
    Point(DVec3),
    Edge([DVec3; 2]),
    Face { n: DVec3, id: Option<u32> },
}

/// Which inferred lines are offered; point inferences and locks always work.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Lines {
    #[default]
    All,
    None,
    /// Only those that relate to edges and faces.
    Relations,
}

#[derive(Default)]
pub struct Infer {
    /// Latest first.
    points: Vec<DVec3>,
    pub centres: Vec<DVec3>,
    edge: Option<[DVec3; 2]>,
    face: Option<(DVec3, Option<u32>)>,
    /// The edge or face hovered last.
    last: Option<Thing>,
    /// What the pointer is on, since when, and whether that has been noted.
    over: Option<(Thing, f64, bool)>,
    pub lines: Lines,
    /// Locked with the down arrow.
    down: Option<(Rel, Thing)>,
    /// Shift is held, and what that keeps.
    shift: bool,
    hold: Option<Bound>,
}

/// What the pointer is bound to, in active coordinates.
#[derive(Clone, Copy, Debug)]
pub enum Bound {
    Rail(Rail),
    Plane(Plane, Via),
}

/// A line the pointer can move along.
#[derive(Clone, Copy, Debug)]
pub struct Rail {
    pub o: DVec3,
    pub d: DVec3,
    pub kind: Kind,
    pub via: Via,
}

impl Rail {
    fn new(o: DVec3, d: DVec3, kind: Kind) -> Self {
        Self { o, d, kind, via: Via { rail: Some((o, d)), ..Via::default() } }
    }
    fn about(self, edge: [DVec3; 2]) -> Self {
        Self { via: Via { edge: Some(edge), ..self.via }, ..self }
    }
    pub fn at(&self, s: f64) -> DVec3 {
        self.o + self.d * s
    }
    pub fn snap(&self, p: DVec3, n: Option<DVec3>) -> Snap {
        Snap { p, kind: self.kind, n, via: self.via }
    }
    /// Foot of the perpendicular from `p`, at right angles in the world.
    pub fn foot(&self, f: &Frame, p: DVec3) -> DVec3 {
        // Along an axis the coordinate itself is taken over, without rounding.
        if let Kind::Axis(i) = self.kind
            && f.vector(AXES[i]).dot(f.vector(p - self.o - AXES[i] * (p - self.o).dot(AXES[i]))).abs() < 1e-12
        {
            return self.at((p - self.o).dot(AXES[i]));
        }
        let (d, v) = (f.vector(self.d), f.vector(p - self.o));
        self.at(v.dot(d) / d.length_squared())
    }
}

impl Infer {
    /// Forgets references and locks, as Esc and changing the tool do.
    pub fn forget(&mut self) {
        *self = Self { lines: self.lines, shift: self.shift, ..Self::default() };
    }
    pub fn forget_point(&mut self, p: DVec3) {
        self.points.retain(|q| q.distance(p) > EPS);
    }
    pub fn release_down(&mut self) {
        self.down = None;
    }
    /// Whether lines relating to edges and faces are wanted.
    pub fn relations(&self) -> bool {
        self.lines != Lines::None
    }
    /// Direction, in the world, that something turns about when locked with the down arrow.
    pub fn down_axis(&self) -> Option<DVec3> {
        match self.down?.1 {
            Thing::Edge([a, b]) => (b - a).try_normalize(),
            Thing::Face { n, .. } => Some(n),
            Thing::Point(_) => None,
        }
    }
    pub fn down(&self) -> Option<Rel> {
        self.down.map(|d| d.0)
    }
}

impl App {
    // ---- learning references ------------------------------------------------------

    fn thing(&self, s: &Snap) -> Option<Thing> {
        let f = self.frame();
        match s.kind {
            k if k.point() => Some(Thing::Point(f.world(s.p))),
            _ if s.via.under.is_some() => s.via.under.map(|e| Thing::Edge(e.map(|p| f.world(p)))),
            Kind::Face if !s.via.locked => s.n.map(|n| Thing::Face { n: f.normal(n), id: s.via.face }),
            _ => None,
        }
    }
    /// Called while the pointer is in the view; `now` is in seconds. Returns how long it
    /// still has to rest before what it is on becomes a reference.
    pub fn notice(&mut self, e: &Pointer, now: f64) -> Option<f64> {
        let Some(thing) = self.thing(&e.snap) else {
            self.infer.over = None;
            return None;
        };
        match &mut self.infer.over {
            Some((over, since, noted)) if *over == thing => {
                let left = DWELL - (now - *since);
                if *noted {
                    return None;
                }
                if left > 0.0 {
                    return Some(left);
                }
                *noted = true;
                // Pausing on the face being drawn on says nothing new; an edge shown before does.
                let edge = self.infer.last.filter(|l| matches!(l, Thing::Edge(_)));
                let start = self.tool().snapping().anchor;
                let level = start.zip(e.snap.n).is_some_and(|(a, n)| (e.snap.p - a).dot(n).abs() < EPS);
                self.learn(&e.snap);
                if level && matches!(self.infer.last, Some(Thing::Face { .. })) {
                    self.infer.last = edge.or(self.infer.last);
                }
                None
            }
            over => {
                *over = Some((thing, now, false));
                Some(DWELL)
            }
        }
    }
    /// A click makes references at once: the next point is likely to relate to it.
    pub fn notice_click(&mut self, e: &Pointer) {
        let edge = self.infer.last.filter(|l| matches!(l, Thing::Edge(_)));
        self.learn(&e.snap);
        if matches!(self.infer.last, Some(Thing::Face { .. })) {
            self.infer.last = edge.or(self.infer.last);
        }
        self.refer_to(Thing::Point(self.frame().world(e.snap.p)));
    }
    fn learn(&mut self, s: &Snap) {
        // A midpoint stands for its edge as well.
        if let (Kind::Mid, Some(e)) = (s.kind, s.via.edge.or(s.via.under)) {
            let f = self.frame();
            self.refer_to(Thing::Edge(e.map(|p| f.world(p))));
        }
        if let Some(thing) = self.thing(s) {
            self.refer_to(thing);
        }
    }
    #[cfg(test)]
    pub fn refer(&mut self, t: Thing) {
        self.refer_to(t);
    }
    fn refer_to(&mut self, t: Thing) {
        match t {
            Thing::Point(p) => {
                self.infer.points.retain(|q| q.distance(p) > EPS);
                self.infer.points.insert(0, p);
                self.infer.points.truncate(4);
                // The rim of a circle has a corner every few pixels.
                let own = self.scene.own_edges.iter().filter(|(id, ..)| self.doc.model.edge(*id).is_some_and(|e| e.curve));
                let own = own.map(|e| [e.1, e.2]);
                let rest = self.rest.edges.iter().filter(|e| e.3).map(|e| [e.1, e.2]);
                let at = own.chain(rest).find(|e| e.iter().any(|q| q.distance(p) < EPS));
                at.into_iter().for_each(|e| self.show_centre(e));
            }
            Thing::Edge(e) => {
                (self.infer.edge, self.infer.last) = (Some(e), Some(t));
                self.show_centre(e);
            }
            Thing::Face { n, id } => (self.infer.face, self.infer.last) = (Some((n, id)), Some(t)),
        }
    }
    fn show_centre(&mut self, e: [DVec3; 2]) {
        if let Some(c) = self.curve_through(e).and_then(|v| centre(&v)) {
            self.infer.centres.retain(|q| q.distance(c) > EPS);
            self.infer.centres.insert(0, c);
            self.infer.centres.truncate(2);
        }
    }
    /// Corners, in the world, of the curve that a segment belongs to.
    fn curve_through(&self, e: [DVec3; 2]) -> Option<Vec<DVec3>> {
        let is = |a: DVec3, b: DVec3| a.distance(e[0]) + b.distance(e[1]) < EPS;
        if let Some((id, ..)) = self.scene.own_edges.iter().find(|(_, a, b)| is(*a, *b)) {
            let (m, f) = (&self.doc.model, self.frame());
            m.edge(*id).filter(|e| e.group > 0)?;
            let ends = m.curve_of(*id).into_iter().filter_map(|i| m.edge(i)).flat_map(|e| [e.a, e.b]);
            let ids: std::collections::BTreeSet<u32> = ends.collect();
            return Some(ids.into_iter().map(|v| f.world(m.v(v))).collect());
        }
        let r = &self.rest;
        let i = r.edges.iter().position(|(_, a, b, _)| is(*a, *b))?;
        let curve = r.curves.get(i).copied().filter(|c| *c > 0)?;
        let mut pts: Vec<DVec3> = vec![];
        for (e, _) in r.edges.iter().zip(&r.curves).filter(|x| *x.1 == curve) {
            for p in [e.1, e.2] {
                if !pts.contains(&p) {
                    pts.push(p);
                }
            }
        }
        Some(pts)
    }

    // ---- locks -----------------------------------------------------------------------

    /// An arrow key locks to an axis; the same one again releases it.
    pub fn lock_axis(&mut self, i: usize) {
        self.lock = if self.lock == Some(i) { None } else { Some(i) };
        self.infer.down = None;
    }
    /// The down arrow: parallel, then square, to the edge or face hovered last, then free.
    pub fn lock_relation(&mut self) {
        self.lock = None;
        self.infer.down = match (self.infer.down, self.infer.last) {
            (Some((Rel::Parallel, t @ Thing::Edge(_))), _) => Some((Rel::Perpendicular, t)),
            (Some(_), _) => None,
            (None, Some(t)) => Some((Rel::Parallel, t)),
            (None, None) => {
                let text = self.t(
                    "Önce bir kenarın ya da yüzeyin üzerinde kısa bir süre bekle",
                    "First rest on an edge or a face for a moment",
                );
                self.note = text.into();
                None
            }
        };
    }
    /// Shift keeps whatever is inferred right now for as long as it is held.
    pub fn hold(&mut self, down: bool, e: &Pointer) -> bool {
        if self.infer.shift == down {
            return false;
        }
        self.infer.shift = down;
        self.infer.hold = None;
        // It must not undo a lock made with an arrow.
        if down && self.lock.is_none() && self.infer.down.is_none() {
            self.infer.hold = self.to_hold(&e.snap);
        }
        true
    }
    fn to_hold(&self, s: &Snap) -> Option<Bound> {
        let Snapping { anchor, axes, .. } = self.tool().snapping();
        // A line's own point comes first; the other one only said how far.
        let own = s.via.from[0].filter(|_| matches!(s.kind, Kind::From(_)));
        let via = Via { from: [own, None], ..s.via };
        if let Some((o, d)) = s.via.rail {
            return Some(Bound::Rail(Rail { o, d, kind: s.kind, via }));
        }
        match (s.kind, anchor) {
            (Kind::Face, _) => Some(Bound::Plane(Plane::new(s.p, s.n?), via)),
            (Kind::Free, _) => None,
            (Kind::Edge, None) => {
                let [a, b] = s.via.edge?;
                Some(Bound::Rail(Rail::new(a, b - a, Kind::Along(Rel::Extension)).about([a, b])))
            }
            (_, Some(a)) if axes && self.dist(a, s.p) > EPS => {
                Some(Bound::Rail(Rail::new(a, s.p - a, Kind::Along(Rel::Through))))
            }
            _ => None,
        }
    }
    /// Normal of the plane that arrows or Shift lock, for tools that draw on a plane.
    pub fn lock_normal(&self) -> Option<DVec3> {
        let f = self.frame();
        self.lock.map(|i| AXES[i]).or_else(|| match self.infer.down?.1 {
            Thing::Edge([a, b]) => (f.local(b) - f.local(a)).try_normalize(),
            Thing::Face { n, .. } => Some(f.local_normal(n)),
            Thing::Point(_) => None,
        })
    }
    /// Shift before the first click of a shape keeps the plane it would be on.
    pub fn held_normal(&self, ctx: &Snapping) -> Option<DVec3> {
        match self.infer.hold {
            Some(Bound::Plane(pl, _)) if !ctx.axes && ctx.anchor.is_none() => Some(pl.n),
            _ => None,
        }
    }
    /// What keys keep the pointer on.
    pub fn bound(&self, ctx: &Snapping, n: Option<DVec3>) -> Option<Bound> {
        if !ctx.axes {
            return None;
        }
        if let Some(a) = ctx.anchor {
            if let Some(i) = self.lock {
                return Some(Bound::Rail(Rail::new(a, AXES[i], Kind::Axis(i))));
            }
            let f = self.frame();
            match self.infer.down {
                Some((Rel::Parallel, Thing::Edge(e))) => {
                    let [p, q] = e.map(|p| f.local(p));
                    return Some(Bound::Rail(Rail::new(a, q - p, Kind::Along(Rel::Parallel)).about([p, q])));
                }
                Some((_, Thing::Edge(e))) => return self.square(a, e, n).into_iter().next().map(Bound::Rail),
                Some((_, Thing::Face { n, id })) => {
                    return Some(Bound::Plane(Plane::new(a, f.local_normal(n)), Via { face: id, ..Via::default() }));
                }
                _ => {}
            }
        }
        self.infer.hold
    }

    // ---- lines on offer ------------------------------------------------------------------

    pub fn axis_rails(&self, ctx: &Snapping) -> Vec<(Rail, f32)> {
        let free = ctx.axes && self.infer.lines == Lines::All;
        let anchor = ctx.anchor.filter(|_| free);
        anchor.into_iter().flat_map(|a| (0..3).map(move |i| (Rail::new(a, AXES[i], Kind::Axis(i)), 0.0))).collect()
    }
    /// Lines from references, with a handicap in screen points for the less specific ones.
    pub fn other_rails(&self, ctx: &Snapping, n: Option<DVec3>) -> Vec<(Rail, f32)> {
        let mut v = vec![];
        let f = self.frame();
        let anchor = ctx.anchor.filter(|_| ctx.axes);
        if self.infer.relations() {
            if let Some(a) = anchor {
                for (e, end) in self.edges_through(a, ctx) {
                    if end {
                        let [p, q] = e.map(|p| f.local(p));
                        v.push((Rail::new(a, q - p, Kind::Along(Rel::Extension)).about([p, q]), 0.0));
                    }
                    v.extend(self.square(a, e, n).into_iter().map(|r| (r, 0.0)));
                }
                if let Some((n, id)) = self.infer.face {
                    let d = f.local(f.world(a) + n) - a;
                    let r = Rail::new(a, d, Kind::Along(Rel::Normal));
                    v.push((Rail { via: Via { face: id, ..r.via }, ..r }, 0.0));
                }
            }
            if let Some(e) = self.infer.edge {
                let [p, q] = e.map(|p| f.local(p));
                let on = |a: DVec3| Rail::new(p, q - p, Kind::Free).foot(&f, a).distance(a) < EPS;
                match anchor {
                    Some(a) if !on(a) => {
                        v.push((Rail::new(a, q - p, Kind::Along(Rel::Parallel)).about([p, q]), 0.0));
                        v.extend(self.square(a, e, n).into_iter().map(|r| (r, 0.0)));
                    }
                    Some(_) => {}
                    None => v.push((Rail::new(q, q - p, Kind::Along(Rel::Extension)).about([p, q]), 1.0)),
                }
            }
        }
        if self.infer.lines == Lines::All {
            // Something held without a line to follow is only moved by what it is brought onto.
            let wanted = ctx.held.is_none() || ctx.axes;
            for p in self.references().filter(|p| wanted && ctx.anchor.is_none_or(|a| a.distance(*p) > EPS)) {
                for (i, d) in AXES.into_iter().enumerate() {
                    let r = Rail::new(p, d, Kind::From(i));
                    v.push((Rail { via: Via { from: [Some((p, i)), None], ..r.via }, ..r }, 2.0));
                }
            }
        }
        v
    }
    /// Points hovered before.
    fn references(&self) -> impl Iterator<Item = DVec3> + '_ {
        let f = self.frame();
        self.infer.points.iter().map(move |p| f.local(*p))
    }
    /// Places on a line that are level, along an axis, with a point hovered before:
    /// that point, the axis, and the place.
    pub fn levels(&self, r: Rail) -> impl Iterator<Item = (DVec3, usize, DVec3)> + '_ {
        let wanted = self.infer.lines == Lines::All || r.via.locked;
        self.references().filter(move |_| wanted).flat_map(move |q| {
            (0..3).filter_map(move |i| {
                let (s, t) = segment_cross(r.o, r.o + r.d, q, q + AXES[i])?;
                let p = r.at(s);
                (p.distance(q + AXES[i] * t) < EPS && t.abs() > EPS && p.distance(r.o) > EPS).then_some((q, i, p))
            })
        })
    }
    /// Straight edges that the anchor lies on, in the world, and whether at an end.
    fn edges_through(&self, a: DVec3, ctx: &Snapping) -> Vec<([DVec3; 2], bool)> {
        let w = self.frame().world(a);
        let m = &self.doc.model;
        let straight = |id: u32| m.edge(id).is_some_and(|e| !e.curve && !ctx.skips_vert(e.a) && !ctx.skips_vert(e.b));
        let own = self.scene.own_edges.iter().map(|e| (Some(e.0), e.1, e.2));
        let rest = self.rest.edges.iter().filter(|e| !e.3).map(|e| (None, e.1, e.2));
        let guides = self.scene.guides.iter().chain(&self.rest.guides).map(|e| (None, e.1, e.2));
        let mut v = vec![];
        for (id, p, q) in own.chain(rest).chain(guides) {
            let (d, r) = (q - p, w - p);
            let t = r.dot(d) / d.length_squared();
            let near = (-1e-3..=1.001).contains(&t) && (r - d * t).length_squared() < EPS * EPS;
            if near && id.is_none_or(straight) {
                v.push(([p, q], w.distance(p) < EPS || w.distance(q) < EPS));
                if v.len() == 6 {
                    break;
                }
            }
        }
        v
    }
    /// Lines through `a` square to an edge (given in the world). A line in space has many;
    /// the ones wanted are towards the edge, or in a plane one is likely to be drawing on.
    fn square(&self, a: DVec3, e: [DVec3; 2], n: Option<DVec3>) -> Vec<Rail> {
        let f = self.frame();
        let (w, u) = (f.world(a), (e[1] - e[0]).normalize_or_zero());
        let off = w - e[0] - u * (w - e[0]).dot(u);
        let mut dirs: Vec<DVec3> = off.try_normalize().filter(|_| off.length() > EPS).into_iter().collect();
        for n in [n.map(|n| f.normal(n)), Some(f.normal(DVec3::Z))].into_iter().flatten() {
            let d = n.cross(u);
            if n.dot(u).abs() < 1e-6 && !dirs.iter().any(|x| x.dot(d).abs() > 1.0 - 1e-9) {
                dirs.push(d);
            }
        }
        if dirs.is_empty() {
            dirs.extend(self.camera.forward().cross(u).try_normalize());
        }
        let edge = e.map(|p| f.local(p));
        let rail = |d: DVec3| Rail::new(a, f.local(w + d) - a, Kind::Along(Rel::Perpendicular)).about(edge);
        dirs.into_iter().map(rail).collect()
    }
}

/// Centre of the circle through the corners of a circle or arc. Some of them may lie on a
/// side, where something was joined to it later.
fn centre(v: &[DVec3]) -> Option<DVec3> {
    let n = v.len();
    if n < 3 {
        return None;
    }
    (0..n.min(6)).find_map(|k| {
        let [a, b, c] = [k, k + n / 3, k + 2 * n / 3].map(|i| v[i % n]);
        let (x, y) = (b - a, c - a);
        let m = x.cross(y);
        if m.length_squared() < 1e-20 {
            return None;
        }
        let o = a + (m.cross(x) * y.length_squared() + y.cross(m) * x.length_squared()) / (2.0 * m.length_squared());
        let (r, m) = (o.distance(a), m.normalize());
        let tol = EPS + r * 1e-6;
        let on = v.iter().filter(|p| (p.distance(o) - r).abs() < tol && (**p - o).dot(m).abs() < tol).count();
        (on >= 3.max(n * 2 / 3)).then_some(o)
    })
}
