//! Where faces meet: the kernel under Intersect Faces, the solid tools and sections.
//!
//! `meet` gives the segments two faces have in common, whether they cross, touch or lie
//! in one plane. `Graph` splits a set of segments wherever they cross or run into each
//! other, so that everything that meets somewhere has a vertex there, the same one.

use super::{Model, key};
use crate::geom::*;
use glam::{DAffine3, DVec2, DVec3};
use std::collections::{HashMap, HashSet};

/// A face on its own, ready to be intersected.
pub struct Sheet {
    pub loops: Vec<Vec<DVec3>>,
    pub pl: Plane,
    basis: Basis,
    flat: Vec<Vec<DVec2>>,
    lo: DVec3,
    hi: DVec3,
}

impl Sheet {
    /// `n` is the unit normal around which the outer loop runs counter-clockwise.
    pub fn new(loops: Vec<Vec<DVec3>>, n: DVec3) -> Self {
        let pl = Plane::new(loops[0][0], n);
        let basis = pl.basis();
        let flat = loops.iter().map(|l| l.iter().map(|&p| basis.to2(p)).collect()).collect();
        let (lo, hi) = loops[0].iter().fold((loops[0][0], loops[0][0]), |(l, h), p| (l.min(*p), h.max(*p)));
        Self { loops, pl, basis, flat, lo, hi }
    }
    /// The face placed by `xf`. In triangles where the transform has magnified a small bend.
    pub fn placed(m: &Model, f: &super::Face, xf: &DAffine3, out: &mut Vec<Sheet>) {
        let at = |v: &u32| xf.transform_point3(m.v(*v));
        let mut loops: Vec<Vec<DVec3>> = f.loops.iter().map(|l| l.iter().map(at).collect()).collect();
        if crate::frame::mirrored(xf) {
            loops.iter_mut().for_each(|l| l.reverse());
        }
        let Some(n) = newell(&loops[0]).try_normalize() else { return };
        let pl = Plane::new(loops[0][0], n);
        if loops.iter().flatten().all(|&p| pl.contains(p)) {
            return out.push(Self::new(loops, n));
        }
        for t in m.triangles(f) {
            let t = t.map(|v| at(&v));
            if let Some(n) = newell(&t).try_normalize() {
                out.push(Self::new(vec![t.to_vec()], n));
            }
        }
    }
    fn rim(&self) -> impl Iterator<Item = (DVec3, DVec3)> + '_ {
        self.loops.iter().flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])))
    }
    /// Distance of a point in the plane from the contour, negative inside the face.
    fn depth(&self, p: DVec3) -> f64 {
        let p = self.basis.to2(p);
        let mut d = f64::INFINITY;
        for l in &self.flat {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                d = d.min((a + (b - a) * t).distance_squared(p));
            }
        }
        let d = d.sqrt();
        if inside(p, self.flat.iter().map(|l| &l[..])) { -d } else { d }
    }
    fn flat_on(&self, pl: &Plane, tol: f64) -> bool {
        self.loops.iter().flatten().all(|&p| pl.dist(p).abs() < tol)
    }
    /// Lying in one plane, as far as `tol` can tell.
    pub fn coplanar(&self, o: &Sheet, tol: f64) -> bool {
        self.flat_on(&o.pl, tol) || o.flat_on(&self.pl, tol)
    }
    /// Points where the contour meets a plane; none when it stays on one side.
    fn pierce(&self, pl: &Plane, tol: f64, out: &mut Vec<DVec3>) {
        let side = |p: DVec3| Some(pl.dist(p)).filter(|d| d.abs() >= tol).unwrap_or(0.0);
        for (a, b) in self.rim() {
            let (s, t) = (side(a), side(b));
            if s == 0.0 {
                out.push(a);
            } else if s * t < 0.0 {
                // The same from both faces beside the edge, whichever way their contours run.
                let (a, b, s, t) = if a.to_array() < b.to_array() { (a, b, s, t) } else { (b, a, t, s) };
                out.push(a + (b - a) * (s / (s - t)));
            }
        }
    }
}

/// Segments along which two faces meet, each passed to `out` with whether it runs through
/// the inside of both, or, of faces in one plane, through the inside of one.
pub fn meet(f: &Sheet, g: &Sheet, tol: f64, out: &mut dyn FnMut(DVec3, DVec3, bool)) {
    if f.coplanar(g, tol) {
        for (x, y) in [(f, g), (g, f)] {
            for (a, b) in x.rim() {
                let (d, l) = (b - a, a.distance(b));
                let mut at = vec![(0.0, a), (1.0, b)];
                for (p, q) in y.rim() {
                    let t = (p - a).dot(d) / (l * l);
                    if t > 0.0 && t < 1.0 && (a + d * t).distance(p) < 2.0 * tol {
                        at.push((t, p));
                    }
                    if let Some((s, t)) = segment_cross(a, b, p, q)
                        && (0.0..=1.0).contains(&s)
                        && (0.0..=1.0).contains(&t)
                    {
                        at.push((s, a + d * s));
                    }
                }
                along(at, tol, &mut |p, q| {
                    let d = y.depth((p + q) * 0.5);
                    if d < tol {
                        out(p, q, d < -tol);
                    }
                });
            }
        }
        return;
    }
    let (mut at, mut of_g) = (vec![], vec![]);
    f.pierce(&g.pl, tol, &mut at);
    g.pierce(&f.pl, tol, &mut of_g);
    if at.is_empty() || of_g.is_empty() {
        return;
    }
    at.append(&mut of_g);
    let Some(dir) = f.pl.n.cross(g.pl.n).try_normalize() else { return };
    along(at.into_iter().map(|p| (p.dot(dir), p)).collect(), tol, &mut |p, q| {
        let m = (p + q) * 0.5;
        let (d, e) = (f.depth(m), g.depth(m));
        if d < tol && e < tol {
            out(p, q, d < -tol && e < -tol);
        }
    });
}

/// Passes on the intervals between points sorted by their first member, skipping tiny ones.
fn along(mut at: Vec<(f64, DVec3)>, tol: f64, out: &mut dyn FnMut(DVec3, DVec3)) {
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.dedup_by(|b, a| a.1.distance(b.1) < tol);
    at.windows(2).for_each(|w| out(w[0].1, w[1].1));
}

/// Calls `f` for each pair of boxes, one from each list, that overlap.
pub fn overlaps(a: &[(DVec3, DVec3)], b: &[(DVec3, DVec3)], mut f: impl FnMut(usize, usize)) {
    let all = || a.iter().chain(b);
    let Some(&(lo, hi)) = all().next() else { return };
    let (lo, hi) = all().fold((lo, hi), |(l, h), b| (l.min(b.0), h.max(b.1)));
    // Sweep along the axis on which the boxes are thinnest.
    let sum: DVec3 = all().map(|b| b.1 - b.0).sum();
    let thick = sum / (hi - lo).max(DVec3::splat(1e-30));
    let axis = (0..3).min_by(|&i, &j| thick[i].total_cmp(&thick[j])).unwrap();
    let mut order: Vec<(f64, bool, usize)> = vec![];
    order.extend(a.iter().enumerate().map(|(i, b)| (b.0[axis], false, i)));
    order.extend(b.iter().enumerate().map(|(i, b)| (b.0[axis], true, i)));
    order.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (mut open_a, mut open_b): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    let touch = |x: &(DVec3, DVec3), y: &(DVec3, DVec3)| x.0.cmple(y.1).all() && y.0.cmple(x.1).all();
    for (at, second, i) in order {
        let (mine, other, own, others) =
            if second { (&mut open_b, &mut open_a, b, a) } else { (&mut open_a, &mut open_b, a, b) };
        other.retain(|&j| others[j].1[axis] >= at);
        for &j in other.iter().filter(|&&j| touch(&own[i], &others[j])) {
            if second { f(j, i) } else { f(i, j) }
        }
        mine.push(i);
    }
}

/// Boxes around faces, a little larger so that touching counts.
pub fn boxes(s: &[Sheet], tol: f64) -> Vec<(DVec3, DVec3)> {
    s.iter().map(|s| (s.lo - tol, s.hi + tol)).collect()
}

/// Points, those closer than `tol` being one.
pub struct Points {
    pub at: Vec<DVec3>,
    cells: HashMap<[i64; 3], Vec<u32>>,
    tol: f64,
}

impl Points {
    pub fn new(tol: f64) -> Self {
        Self { at: vec![], cells: HashMap::new(), tol }
    }
    fn cell(&self, p: DVec3) -> [i64; 3] {
        (p / (self.tol * 4.0)).floor().to_array().map(|c| c as i64)
    }
    pub fn add(&mut self, p: DVec3) -> u32 {
        let (lo, hi) = (self.cell(p - self.tol), self.cell(p + self.tol));
        let mut best: Option<(f64, u32)> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    for &i in self.cells.get(&[x, y, z]).into_iter().flatten() {
                        let d = self.at[i as usize].distance(p);
                        if d < self.tol && best.is_none_or(|b| d < b.0) {
                            best = Some((d, i));
                        }
                    }
                }
            }
        }
        if let Some((_, i)) = best {
            return i;
        }
        let i = self.at.len() as u32;
        self.at.push(p);
        self.cells.entry(self.cell(p)).or_default().push(i);
        i
    }
}

/// Segments between shared points. What belongs to a segment is known by its number.
pub struct Graph {
    pub points: Points,
    pub segs: Vec<(u32, u32)>,
}

impl Graph {
    pub fn new(tol: f64) -> Self {
        Self { points: Points::new(tol), segs: vec![] }
    }
    pub fn at(&self, i: u32) -> DVec3 {
        self.points.at[i as usize]
    }
    pub fn add(&mut self, a: DVec3, b: DVec3) {
        let s = (self.points.add(a), self.points.add(b));
        self.segs.push(s);
    }
    /// For each segment, the points it runs through from end to end. Nothing but points is
    /// shared by the pieces afterwards.
    pub fn split(&mut self) -> Vec<Vec<u32>> {
        let tol = self.points.tol;
        let around = |g: &Self| -> Vec<(DVec3, DVec3)> {
            let ends = g.segs.iter().map(|s| (g.at(s.0), g.at(s.1)));
            ends.map(|(a, b)| (a.min(b) - tol, a.max(b) + tol)).collect()
        };
        let boxes = around(self);
        let mut cross = vec![];
        overlaps(&boxes, &boxes, |i, j| {
            let ((a, b), (c, d)) = (self.segs[i], self.segs[j]);
            if i >= j || a == b || c == d || [c, d].contains(&a) || [c, d].contains(&b) {
                return;
            }
            let [a, b, c, d] = [a, b, c, d].map(|v| self.at(v));
            if let Some((s, t)) = segment_cross(a, b, c, d) {
                let (x, y) = (a + (b - a) * s, c + (d - c) * t);
                if s > 0.0 && s < 1.0 && t > 0.0 && t < 1.0 && x.distance(y) < tol {
                    cross.push((x + y) * 0.5);
                }
            }
        });
        for p in cross {
            self.points.add(p);
        }
        let dots: Vec<(DVec3, DVec3)> = self.points.at.iter().map(|&p| (p, p)).collect();
        let mut on: Vec<Vec<(f64, u32)>> = self.segs.iter().map(|_| vec![]).collect();
        overlaps(&boxes, &dots, |i, v| {
            let (a, b) = self.segs[i];
            let v = v as u32;
            if a == b || v == a || v == b {
                return;
            }
            let (p, o, d) = (self.at(v), self.at(a), self.at(b) - self.at(a));
            let t = (p - o).dot(d) / d.length_squared();
            if t > 0.0 && t < 1.0 && (o + d * t).distance(p) < tol {
                on[i].push((t, v));
            }
        });
        let through = self.segs.iter().zip(on).map(|(&(a, b), mut on)| {
            if a == b {
                return vec![a];
            }
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            std::iter::once(a).chain(on.into_iter().map(|x| x.1)).chain([b]).collect()
        });
        through.collect()
    }
}

/// Segments along which faces of the one list meet those of the other. `skip` leaves out pairs.
pub fn meets(a: &[Sheet], b: &[Sheet], skip: impl Fn(usize, usize) -> bool) -> Vec<(DVec3, DVec3)> {
    let mut out = vec![];
    overlaps(&boxes(a, EPS), &boxes(b, EPS), |i, j| {
        if !skip(i, j) {
            meet(&a[i], &b[j], EPS, &mut |p, q, _| out.push((p, q)));
        }
    });
    // The same edge turns up once for each of the faces beside it.
    let mut g = Graph::new(EPS);
    out.iter().for_each(|&(a, b)| g.add(a, b));
    let mut seen = HashSet::new();
    let mut once = vec![];
    for c in g.split() {
        for w in c.windows(2) {
            if w[0] != w[1] && seen.insert(key(w[0], w[1])) {
                once.push((g.at(w[0]), g.at(w[1])));
            }
        }
    }
    once
}

impl Model {
    /// Adds segments that split the faces they lie on without closing any new ones.
    /// Returns the edges along them that were not there before.
    pub fn score(&mut self, segs: &[(DVec3, DVec3)]) -> HashSet<u32> {
        let n = self.edges.len() as u32;
        for &(a, b) in segs {
            self.insert_segment(a, b, false, false);
        }
        // Pieces of edges that were split are new as well, but lie where there was one before.
        let on = |m: &Self, e: &super::Edge| {
            let c = (m.v(e.a) + m.v(e.b)) * 0.5;
            segs.iter().any(|&(a, b)| super::on_segment(c, a, b))
        };
        let used = self.edge_faces();
        let fresh: HashSet<u32> =
            self.edges().filter(|(i, e)| *i >= n && !used.contains_key(i) && on(self, e)).map(|x| x.0).collect();
        let mut planes: Vec<Plane> = vec![];
        for &i in &fresh {
            let e = self.edge(i).unwrap();
            let c = (self.v(e.a) + self.v(e.b)) * 0.5;
            for (_, f) in self.faces() {
                let pl = self.plane(f);
                if pl.contains(self.v(e.a))
                    && pl.contains(self.v(e.b))
                    && !planes.iter().any(|q| q.same(&pl))
                    && inside(pl.basis().to2(c), self.loops2(f, &pl.basis()).iter().map(|l| &l[..]))
                {
                    planes.push(pl);
                }
            }
        }
        for pl in planes {
            self.replan(&pl, &HashSet::new(), &[]);
        }
        fresh
    }
}
