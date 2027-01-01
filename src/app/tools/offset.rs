//! Parallel copies of a face's outline or of a chain of edges.

use super::{Pointer, Tool, ToolInfo};
use crate::app::snap::Snapping;
use crate::app::{App, PREVIEW};
use crate::geom::{Basis, EPS, area2};
use crate::model::Model;
use crate::offset::{Origin, chain, distance, region};
use crate::render::Item;
use eframe::egui::{Key, Painter, Stroke};
use glam::{DVec2, DVec3};
use std::collections::{HashMap, HashSet};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Ofset",
    en: "Offset",
    key: Some(Key::F),
    icon: |i| {
        i.line(&[(3., 5.), (21., 5.), (21., 20.), (3., 20.), (3., 5.)]);
        i.accent(&[(7.5, 9.5), (16.5, 9.5), (16.5, 15.5), (7.5, 15.5), (7.5, 9.5)]);
        i.dot(12., 5., 1.6);
    },
    make: || Box::new(Offset::default()),
};

/// An outline laid flat in the world, where distances are true.
struct Outline {
    plane: Basis,
    /// The face's plane in active coordinates, on which results have to lie.
    local: crate::geom::Plane,
    /// Counter-clockwise outside, clockwise holes; or a single open chain.
    loops: Vec<Vec<DVec2>>,
    /// The curve or polygon each edge belongs to, if any, counting through all loops, and
    /// whether it is a curve.
    curve: Vec<Option<(u32, bool)>>,
    kind: Shape,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// A face; only this one of its loops moves.
    Face(usize),
    /// Selected edges forming a loop.
    Ring,
    Chain,
}

/// Local segments; those of one curve (`Some(true)`) or polygon (`Some(false)`) stay together.
type Lines = Vec<(Vec<(DVec3, DVec3)>, Option<bool>)>;

impl Outline {
    fn of_face(app: &App, id: u32, near: DVec3) -> Option<Self> {
        let (m, f) = (&app.doc.model, app.frame());
        let face = m.face(id)?;
        let mut o = Self::flat(app, face.loops.clone(), face.n, Shape::Face(0))?;
        // The loop next to the pointer is the one meant.
        let p = o.plane.to2(f.world(near));
        let gap = |i: &usize| distance(p, &o.loops[*i], true).0;
        o.kind = Shape::Face((0..o.loops.len()).min_by(|a, b| gap(a).total_cmp(&gap(b)))?);
        Some(o)
    }
    /// Two or more connected edges in one plane, forming a simple chain or loop.
    fn of_edges(app: &App, ids: &HashSet<u32>) -> Option<Self> {
        let m = &app.doc.model;
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in ids.iter().filter_map(|&i| m.edge(i)) {
            next.entry(e.a).or_default().push(e.b);
            next.entry(e.b).or_default().push(e.a);
        }
        if ids.len() < 2 || next.values().any(|n| n.len() > 2) {
            return None;
        }
        let end = next.iter().filter(|(_, n)| n.len() == 1).map(|x| *x.0).min();
        let first = end.or_else(|| next.keys().copied().min())?;
        let mut l = vec![first];
        let mut before = u32::MAX;
        while let Some(&v) = next[l.last()?].iter().find(|v| **v != before && (end.is_some() || l.len() < 2 || **v != first)) {
            before = *l.last()?;
            l.push(v);
        }
        if l.len() != next.len() {
            return None;
        }
        let at = |v: u32| m.v(v);
        let far = l.iter().map(|&v| at(v) - at(first)).max_by(|a, b| a.length().total_cmp(&b.length()))?;
        let n = l.iter().map(|&v| (at(v) - at(first)).cross(far)).max_by(|a, b| a.length().total_cmp(&b.length()))?;
        // A straight run lies in many planes; take one that looks natural.
        let n = n.try_normalize().filter(|n| n.length() > 0.5).or_else(|| {
            let side = if far.normalize().z.abs() < 0.99 { DVec3::Z } else { DVec3::X };
            (side - far.normalize() * side.dot(far.normalize())).try_normalize()
        })?;
        let pl = crate::geom::Plane::new(at(first), n);
        if !l.iter().all(|&v| pl.contains(at(v))) {
            return None;
        }
        Self::flat(app, vec![l], n, if end.is_some() { Shape::Chain } else { Shape::Ring })
    }
    fn flat(app: &App, ids: Vec<Vec<u32>>, n: DVec3, kind: Shape) -> Option<Self> {
        let (m, f) = (&app.doc.model, app.frame());
        let at = m.v(*ids.first()?.first()?);
        let plane = Basis::new(f.world(at), f.normal(n));
        let mut ids = ids;
        let flat = |l: &Vec<u32>| l.iter().map(|&v| plane.to2(f.world(m.v(v)))).collect::<Vec<_>>();
        if kind != Shape::Chain && area2(&flat(&ids[0])) < 0.0 {
            ids.iter_mut().for_each(|l| l.reverse());
        }
        let curved = m.edges().filter(|(_, e)| e.group > 0);
        let curved = curved.flat_map(|(_, e)| [(e.a, e.b), (e.b, e.a)].map(|k| (k, (e.group, e.curve))));
        let curved: HashMap<(u32, u32), (u32, bool)> = curved.collect();
        let sides = |l: &Vec<u32>| if kind == Shape::Chain { l.len() - 1 } else { l.len() };
        let is_curve = |l: &Vec<u32>, i: usize| curved.get(&(l[i], l[(i + 1) % l.len()])).copied();
        let curve = ids.iter().flat_map(|l| (0..sides(l)).map(move |i| (l, i))).map(|(l, i)| is_curve(l, i)).collect();
        Some(Self { plane, local: crate::geom::Plane::new(at, n), loops: ids.iter().map(flat).collect(), curve, kind })
    }
    /// Signed distance of a point: positive towards the inside of a face or ring, or to the
    /// left of a chain.
    fn measure(&self, p: DVec2) -> f64 {
        let l = match self.kind {
            Shape::Face(i) => &self.loops[i],
            _ => &self.loops[0],
        };
        let (d, within) = distance(p, l, self.kind != Shape::Chain);
        let left = match self.kind {
            Shape::Face(0) | Shape::Ring => within,
            Shape::Face(_) => !within,
            Shape::Chain => {
                let gap = |w: &[DVec2]| distance(p, w, false).0;
                let side = l.windows(2).min_by(|a, b| gap(a).total_cmp(&gap(b)));
                side.is_some_and(|w| (w[1] - w[0]).perp_dot(p - w[0]) > 0.0)
            }
        };
        if left { d } else { -d }
    }
    /// The new lines at a distance, in active coordinates.
    fn lines(&self, app: &App, d: f64) -> Lines {
        let first = |k: usize| self.loops[..k].iter().map(Vec::len).sum::<usize>();
        let (paths, base) = match self.kind {
            Shape::Chain => (chain(&self.loops[0], d), 0),
            Shape::Ring => (region(&self.loops, &[d]), 0),
            // Inwards the rest of the face is in the way; outwards nothing is.
            Shape::Face(k) if d < 0.0 => {
                let mut l = self.loops[k].clone();
                let hole = k > 0;
                if hole {
                    l.reverse();
                }
                let mut r = region(&[l], &[if hole { -d } else { d }]);
                if hole {
                    // Edges were counted backwards.
                    let n = self.loops[k].len();
                    let turn = |o: &mut Origin| *o = if let Origin::Edge(i) = *o { Origin::Edge((2 * n - 2 - i) % n) } else { *o };
                    r.iter_mut().flat_map(|p| &mut p.of).for_each(turn);
                }
                (r, first(k))
            }
            Shape::Face(k) => {
                let by: Vec<f64> = (0..self.loops.len()).map(|i| if i == k { d } else { 0.0 }).collect();
                (region(&self.loops, &by), 0)
            }
        };
        let f = app.frame();
        let lift = |p: DVec2| {
            let q = f.local(self.plane.o + self.plane.u * p.x + self.plane.v * p.y);
            q - self.local.n * self.local.dist(q)
        };
        let mut out: Lines = vec![];
        for p in &paths {
            let mut before = None;
            let mut runs: Vec<(Vec<(DVec3, DVec3)>, Option<(u32, bool)>)> = vec![];
            for (a, b, of) in p.sides() {
                let curve = match of {
                    Origin::Edge(i) => self.curve[base + i],
                    Origin::Corner => None,
                    Origin::Fixed | Origin::Cut => {
                        before = None;
                        continue;
                    }
                };
                if before != Some(curve) {
                    runs.push((vec![], curve));
                }
                before = Some(curve);
                if let Some(run) = runs.last_mut() {
                    run.0.push((lift(a), lift(b)));
                }
            }
            // The outline may have started in the middle of a curve.
            if let [first, .., last] = &mut runs[..]
                && first.1.is_some()
                && first.1 == last.1
                && last.0.last().zip(first.0.first()).is_some_and(|(a, b)| a.1.distance(b.0) < EPS)
            {
                last.0.append(&mut first.0);
            }
            out.extend(runs.into_iter().filter(|r| !r.0.is_empty()).map(|(l, curve)| (l, curve.map(|c| c.1))));
        }
        out
    }
}

/// Curves first, so that the straight lines close whatever faces they belong to.
fn draw(m: &mut Model, lines: &Lines) {
    for kind in [Some(true), Some(false), None] {
        lines.iter().filter(|l| l.1 == kind).for_each(|l| match kind {
            Some(false) => m.draw_polygon(&l.0),
            _ => m.draw(&l.0, kind.is_some()),
        });
    }
}

/// What an offset starts from, to find it again when repeating.
#[derive(Clone)]
enum Source {
    Face(u32, DVec3),
    Edges(HashSet<u32>),
}

impl Source {
    fn at(app: &App, e: &Pointer) -> Option<Self> {
        let edges: HashSet<u32> = app.sel.iter().filter_map(|i| if let Item::Edge(e) = i { Some(*e) } else { None }).collect();
        // Edges selected along with their face mean the face.
        if edges.len() > 1 && edges.len() == app.sel.len() && Outline::of_edges(app, &edges).is_some() {
            return Some(Self::Edges(edges));
        }
        let f = app.face_at(e.pos)?;
        let at = app.on_plane(e.pos, &app.doc.model.plane(app.doc.model.face(f)?)).unwrap_or(e.snap.p);
        Some(Self::Face(f, at))
    }
    fn outline(&self, app: &App) -> Option<Outline> {
        match self {
            Self::Face(f, at) => Outline::of_face(app, *f, *at),
            Self::Edges(e) => Outline::of_edges(app, e),
        }
    }
}

struct Op {
    source: Source,
    outline: Outline,
    d: f64,
    lines: Lines,
}

impl Op {
    fn new(app: &App, source: Source) -> Option<Self> {
        Some(Self { outline: source.outline(app)?, source, d: 0.0, lines: vec![] })
    }
    fn set(&mut self, app: &App, d: f64) {
        if d != self.d {
            self.d = d;
            self.lines = if d.abs() < 1e-5 { vec![] } else { self.outline.lines(app, d) };
        }
    }
}

#[derive(Default)]
struct Offset {
    op: Option<Op>,
    /// World distance of the previous use, repeated by a double click.
    last: f64,
    done: Option<(Source, f64)>,
    /// The current press finished an offset; this was `last` before it.
    replaced: Option<f64>,
}

impl Offset {
    fn finish(&mut self, app: &mut App, op: &Op) -> bool {
        app.lock = None;
        if op.lines.is_empty() {
            return false;
        }
        self.last = op.d;
        self.done = Some((op.source.clone(), op.d));
        app.edit(|m| draw(m, &op.lines));
        app.offer_retype();
        true
    }
}

impl Tool for Offset {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.op.is_none() {
            (
                "Bir yüzeyi tıkla ya da önce bağlı kenarlar seç · Çift tıkla: son mesafeyi tekrarla",
                "Click a face, or select connected edges first · Double-click: repeat last distance",
            )
        } else {
            ("Mesafeyi içeri ya da dışarı göster, ya da yaz + Enter", "Move in or out, or type the distance + Enter")
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.replaced = None;
        if let Some(op) = self.op.take() {
            let before = self.last;
            self.replaced = self.finish(app, &op).then_some(before);
        } else {
            self.op = Source::at(app, e).and_then(|s| Op::new(app, s));
            if self.op.is_none() {
                app.hint_locked(e.pos);
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(op) = &mut self.op else { return };
        if let Some(p) = app.onto(e, &op.outline.local) {
            let d = op.outline.measure(op.outline.plane.to2(app.frame().world(p)));
            op.set(app, if e.snap.kind.exact() { d } else { app.unit.round(d) });
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.dragged && self.busy() {
            app.clear_input();
            self.press(app, e);
        }
        if e.clicks == 2 && !e.dragged && self.replaced.unwrap_or(self.last) != 0.0 {
            self.op = None;
            // Between the two clicks the outline already followed the pointer: take that back.
            if let Some(last) = self.replaced.take()
                && let Some(before) = app.undo.pop()
            {
                self.last = last;
                app.restore(before);
                app.rebuild();
            }
            if let Some(mut op) = Source::at(app, e).and_then(|s| Op::new(app, s)) {
                op.set(app, self.last);
                self.finish(app, &op);
            }
        }
    }
    /// The distance goes to the side the pointer is on.
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some((op, len)) = self.op.as_mut().zip(app.unit.parse(text)) else { return false };
        let old = op.d;
        op.set(app, if old < 0.0 { -len } else { len });
        if op.lines.is_empty() {
            op.set(app, old);
            return false;
        }
        self.op.take().is_some_and(|op| self.finish(app, &op))
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some(((source, d), len)) = self.done.clone().zip(app.unit.parse(text)) else { return false };
        let Some(mut op) = Op::new(app, source) else { return false };
        op.set(app, if d < 0.0 { -len } else { len });
        self.finish(app, &op)
    }
    fn cancel(&mut self, _: &mut App) {
        self.op = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Mesafe", "Distance")
    }
    fn busy(&self) -> bool {
        self.op.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping::default()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(op) = &self.op {
            for (a, b) in op.lines.iter().flat_map(|l| &l.0) {
                app.seg(p, *a, *b, Stroke::new(1.8, PREVIEW));
            }
            app.measured(p, e, &app.unit.fmt(op.d.abs()));
            app.mark_snap(p, e);
        } else if let Some(Source::Face(f, _)) = Source::at(app, e) {
            app.tint_item(p, Item::Face(f));
        }
    }
}
