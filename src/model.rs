//! The modelling kernel: welded vertices, edges, and planar faces with holes.
//!
//! Every topological operation is built on `replan`: collect all edges lying in
//! one plane, trace the regions they enclose, and decide per region whether it
//! is a face. Drawing, splitting, erasing and push/pull all reduce to that.

mod beside;
mod build;
mod corner;
mod edges;
pub mod cross;
mod letters;
mod push;
#[cfg(test)]
pub mod same;
mod settle;
mod skin;
mod smooth;
pub mod solid;
mod store;
mod tagged;
mod sweep;

pub use build::{NewEdge, NewFace};
pub use push::Pull;
pub use sweep::{Path, SweepError};

use crate::frame::mirrored;
use crate::geom::*;
use crate::material::{Paint, Paints};
use crate::quick::{Boxes, Map, Marks, Spots};
use beside::Kept;
use glam::{DAffine3, DMat3, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use store::Store;

mod entity;
#[cfg(test)]
pub mod fuzz;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    /// Hidden, smooth-shaded edge (side of an extruded circle).
    #[serde(default)]
    pub soft: bool,
    /// Segment of a curve; extruding it yields soft edges.
    #[serde(default)]
    pub curve: bool,
    /// Edges with the same number are one entity, a curve or, without `curve`, a polygon;
    /// 0 for edges that are on their own.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group: u32,
    /// 0 while visible, else when it was hidden: later ones have higher numbers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
    /// See `tags`; 0 for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
}

impl Edge {
    /// Drawn, picked and snapped to.
    pub fn visible(&self) -> bool {
        !self.soft && self.hidden == 0
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Face {
    /// Outer contour first (CCW around `n`), then holes (CW).
    pub loops: Vec<Vec<u32>>,
    pub n: DVec3,
    #[serde(default)]
    pub color: Paints,
    /// Like `Edge::hidden`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
    /// See `tags`; 0 for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Model {
    verts: Store<DVec3>,
    edges: Store<Edge>,
    faces: Store<Face>,
    #[serde(skip)]
    lookup: Arc<Map<(u32, u32), u32>>,
    #[serde(skip)]
    beside: Kept,
    /// The part of the model an operation is at work in.
    #[serde(skip)]
    near: Option<Box<Near>>,
    /// The curve that added edges belong to, see `with_pen`.
    #[serde(skip)]
    pen: u32,
    /// Tag that new edges and faces get.
    #[serde(skip)]
    pub ink: u32,
    /// What vertices that vanished by welding have become, for the dimensions that hold on to them.
    #[serde(skip)]
    welded: HashMap<u32, u32>,
}

/// What there is in part of a model. Numbers of what has gone since may be among them.
#[derive(Clone, Debug)]
struct Near {
    lo: DVec3,
    hi: DVec3,
    verts: Vec<u32>,
    edges: Vec<u32>,
    faces: Vec<u32>,
}

/// Polygon toggled into a plane by `replan`.
struct Patch {
    loops: Vec<Vec<DVec3>>,
    n: DVec3,
    color: Paints,
    /// Union with existing faces instead of toggling them.
    union: bool,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl Model {
    // ---- access ---------------------------------------------------------

    pub fn v(&self, i: u32) -> DVec3 {
        self.verts[i as usize].expect("live vertex")
    }
    pub fn edge(&self, i: u32) -> Option<&Edge> {
        self.edges.get(i as usize)
    }
    pub fn face(&self, i: u32) -> Option<&Face> {
        self.faces.get(i as usize)
    }
    pub fn verts(&self) -> impl Iterator<Item = (u32, DVec3)> + '_ {
        self.verts.live().map(|(i, v)| (i, *v))
    }
    pub fn edges(&self) -> impl Iterator<Item = (u32, &Edge)> {
        self.edges.live()
    }
    pub fn faces(&self) -> impl Iterator<Item = (u32, &Face)> {
        self.faces.live()
    }
    /// Upper bounds of the numbers of vertices, edges and faces.
    pub fn slots(&self) -> (usize, usize, usize) {
        (self.verts.len(), self.edges.len(), self.faces.len())
    }
    /// The same for models with the same contents, as long as one is a copy of the other.
    pub fn stamps(&self) -> [u64; 3] {
        [self.verts.stamp(), self.edges.stamp(), self.faces.stamp()]
    }
    pub fn is_empty(&self) -> bool {
        self.edges().next().is_none()
    }
    /// Rough size of what it does not share with a copy of it that went its own way; bounds the undo history.
    pub fn bytes_beside(&self, other: &Self) -> usize {
        let index = if Arc::ptr_eq(&self.lookup, &other.lookup) { 0 } else { self.lookup.capacity() * 14 };
        // Contours are two lists, one in the other.
        self.verts.bytes_beside(&other.verts, 0) + self.edges.bytes_beside(&other.edges, 0) + self.faces.bytes_beside(&other.faces, 80) + index
    }

    pub fn plane(&self, f: &Face) -> Plane {
        Plane::new(self.v(f.loops[0][0]), f.n)
    }
    pub fn loops3(&self, f: &Face) -> Vec<Vec<DVec3>> {
        f.loops.iter().map(|l| l.iter().map(|&v| self.v(v)).collect()).collect()
    }
    fn loops2(&self, f: &Face, b: &Basis) -> Vec<Vec<DVec2>> {
        f.loops.iter().map(|l| l.iter().map(|&v| b.to2(self.v(v))).collect()).collect()
    }
    /// Triangles as vertex ids, wound CCW around the face normal.
    pub fn triangles(&self, f: &Face) -> Vec<[u32; 3]> {
        let mut out = vec![];
        self.each_triangle(f, |t| out.push(t));
        out
    }
    /// Passes them on one by one.
    pub fn each_triangle(&self, f: &Face, mut out: impl FnMut([u32; 3])) {
        let b = Basis::new(DVec3::ZERO, f.n);
        if let [l] = &f.loops[..]
            && let 3 | 4 = l.len()
        {
            // Most faces, without putting anything on the heap.
            let at = |i: usize| b.to2(self.v(l[i]));
            if let Some(t) = simple(&[at(0), at(1), at(2), at(l.len() - 1)][..l.len()]) {
                return t.iter().for_each(|t| out([l[t[0]], l[t[1]], l[t[2]]]));
            }
        }
        let l2 = self.loops2(f, &b);
        let ids: Vec<u32> = f.loops.iter().flatten().copied().collect();
        triangulate(&l2).into_iter().for_each(|t| out(t.map(|i| ids[i])))
    }
    pub fn area(&self, f: &Face) -> f64 {
        f.loops.iter().map(|l| newell(&l.iter().map(|&v| self.v(v)).collect::<Vec<_>>()).dot(f.n) * 0.5).sum()
    }
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        self.verts().fold(None, |b, (_, p)| {
            Some(b.map_or((p, p), |(l, h): (DVec3, DVec3)| (l.min(p), h.max(p))))
        })
    }
    pub fn edges_of_face(&self, id: u32) -> Vec<u32> {
        self.face(id).map(|f| self.face_edges(f).collect()).unwrap_or_default()
    }
    /// Volume when every edge is shared by exactly two faces.
    pub fn volume(&self) -> Option<f64> {
        let ef = self.edge_faces();
        if self.is_empty() || self.edges().any(|(i, _)| ef.count(i) != 2) {
            return None;
        }
        let mut six = 0.0;
        for l in self.faces().flat_map(|(_, f)| &f.loops) {
            // Cones over fans; what those of a hole cover is taken away again.
            let o = self.v(l[0]);
            let mut a = self.v(l[1]);
            for &v in &l[2..] {
                let b = self.v(v);
                six += o.dot(a.cross(b));
                a = b;
            }
        }
        Some((six / 6.0).abs())
    }
    /// Everything reachable through shared vertices.
    pub fn connected(&self, seed: &HashSet<u32>) -> HashSet<u32> {
        let mut adj: HashMap<u32, Vec<u32>> = HashMap::new();
        for (_, e) in self.edges() {
            adj.entry(e.a).or_default().push(e.b);
            adj.entry(e.b).or_default().push(e.a);
        }
        let mut seen = seed.clone();
        let mut todo: Vec<u32> = seed.iter().copied().collect();
        while let Some(v) = todo.pop() {
            for &w in adj.get(&v).into_iter().flatten() {
                if seen.insert(w) {
                    todo.push(w);
                }
            }
        }
        seen
    }

    /// Nearest face hit by the ray (the app picks against the renderer's triangles instead).
    #[cfg(test)]
    fn raycast(&self, ray: &Ray) -> Option<(f64, u32)> {
        let mut best: Option<(f64, u32)> = None;
        for (i, f) in self.faces() {
            if let Some(t) = self.hit(f, ray)
                && t > 1e-7
                && best.is_none_or(|b| t < b.0)
            {
                best = Some((t, i));
            }
        }
        best
    }
    fn hit(&self, f: &Face, ray: &Ray) -> Option<f64> {
        let pl = self.plane(f);
        let t = ray.plane(&pl)?;
        let b = Basis::new(DVec3::ZERO, f.n);
        let l2 = self.loops2(f, &b);
        inside(b.to2(ray.at(t)), l2.iter().map(|l| &l[..])).then_some(t)
    }

    // ---- validation / persistence ----------------------------------------

    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str::<Model>(s).map_err(|e| e.to_string())?.validated()
    }
    /// Checks a deserialised model and restores its index.
    pub fn validated(self) -> Result<Self, String> {
        let mut m = self;
        // Far beyond what typing can reach, yet sums and products of such numbers stay finite.
        let sound = |p: &DVec3| p.is_finite() && p.abs().max_element() < 1e60;
        let ok = |v: &u32| m.verts.get(*v as usize).is_some_and(sound);
        for (_, e) in m.edges() {
            if !ok(&e.a) || !ok(&e.b) || e.a == e.b {
                return Err("invalid edge".into());
            }
        }
        for (_, f) in m.faces() {
            let bad_loop = |l: &Vec<u32>| l.len() < 3 || !l.iter().all(ok);
            if f.loops.is_empty() || f.loops.iter().any(bad_loop) || !((f.n.length() - 1.0).abs() < 1e-6) {
                return Err("invalid face".into());
            }
        }
        m.reindex();
        m.renumber_curves(1);
        for (_, f) in m.faces() {
            if m.face_edges(f).count() != f.loops.iter().map(Vec::len).sum::<usize>() {
                return Err("face without edges".into());
            }
        }
        Ok(m)
    }
    fn reindex(&mut self) {
        self.lookup = Arc::new(self.edges().map(|(i, e)| (key(e.a, e.b), i)).collect());
    }

    // ---- primitive edits --------------------------------------------------

    /// Lets insertions within a region look only at what is there, when `f` does many of them.
    fn within<R>(&mut self, (lo, hi): (DVec3, DVec3), f: impl FnOnce(&mut Self) -> R) -> R {
        let old = self.near.take();
        let (from, to) = (lo - 4.0 * EPS, hi + 4.0 * EPS);
        let meets = |a: DVec3, b: DVec3| a.min(b).cmple(to).all() && a.max(b).cmpge(from).all();
        let verts: Vec<u32> = self.verts().filter(|(_, p)| meets(*p, *p)).map(|x| x.0).collect();
        let edges = self.edges().filter(|(_, e)| meets(self.v(e.a), self.v(e.b))).map(|x| x.0).collect();
        let faces = self.faces().filter(|(_, f)| {
            let b = self.reach(&f.loops);
            meets(b.0, b.1)
        });
        let faces = faces.map(|x| x.0).collect();
        self.near = Some(Box::new(Near { lo, hi, verts, edges, faces }));
        let r = f(self);
        self.near = old;
        r
    }
    /// Box around contours. Those of holes need not lie within that of the outer one: moving
    /// corners of a face about can leave them anywhere.
    fn reach(&self, loops: &[Vec<u32>]) -> (DVec3, DVec3) {
        loops.iter().flatten().map(|&v| self.v(v)).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, p| (b.0.min(p), b.1.max(p)))
    }
    /// What an operation has gathered, if that covers a region.
    fn near(&self, lo: DVec3, hi: DVec3) -> Option<&Near> {
        self.near.as_deref().filter(|n| n.lo.cmple(lo).all() && n.hi.cmpge(hi).all())
    }
    /// Vertices that may be in a region, in ascending order.
    fn verts_near(&self, lo: DVec3, hi: DVec3) -> impl Iterator<Item = (u32, DVec3)> + '_ {
        let n = self.near(lo, hi);
        let few = n.into_iter().flat_map(|n| &n.verts).filter_map(|&i| Some((i, *self.verts.get(i as usize)?)));
        few.chain(self.verts().take(if n.is_some() { 0 } else { usize::MAX }))
    }
    /// The same for edges.
    fn edges_near(&self, lo: DVec3, hi: DVec3) -> impl Iterator<Item = (u32, &Edge)> {
        let n = self.near(lo, hi);
        let few = n.into_iter().flat_map(|n| &n.edges).filter_map(|&i| Some((i, self.edge(i)?)));
        few.chain(self.edges().take(if n.is_some() { 0 } else { usize::MAX }))
    }

    fn vertex_at(&self, p: DVec3) -> Option<u32> {
        self.verts_near(p, p).find(|(_, q)| q.distance_squared(p) < EPS * EPS).map(|x| x.0)
    }
    fn push_vertex(&mut self, p: DVec3) -> u32 {
        let v = self.verts.push(p);
        self.near.iter_mut().for_each(|n| n.verts.push(v));
        v
    }
    /// Welds to an existing vertex, or splits the edge the point lies on.
    fn add_vertex(&mut self, p: DVec3) -> u32 {
        if let Some(v) = self.vertex_at(p) {
            return v;
        }
        let (lo, hi) = (p - EPS, p + EPS);
        let on = self.edges_near(p, p).find_map(|(i, e)| {
            let (a, b) = (self.v(e.a), self.v(e.b));
            if a.max(b).cmplt(lo).any() || a.min(b).cmpgt(hi).any() {
                return None;
            }
            let d = b - a;
            let t = (p - a).dot(d) / d.length_squared();
            (t > 0.0 && t < 1.0 && (a + d * t).distance_squared(p) < EPS * EPS).then_some(i)
        });
        let v = self.push_vertex(p);
        if let Some(e) = on {
            self.split_edge(e, v);
        }
        v
    }
    fn add_edge(&mut self, a: u32, b: u32, soft: bool, curve: bool) -> u32 {
        if let Some(&e) = self.lookup.get(&key(a, b)) {
            return e;
        }
        let i = self.edges.push(Edge { a, b, soft, curve, group: self.pen, hidden: 0, tag: self.ink });
        Arc::make_mut(&mut self.lookup).insert(key(a, b), i);
        self.near.iter_mut().for_each(|n| n.edges.push(i));
        i
    }
    /// Adds an edge with the properties of another one.
    fn add_edge_like(&mut self, a: u32, b: u32, like: Edge) -> u32 {
        let n = self.edges.len();
        let i = self.add_edge(a, b, like.soft, like.curve);
        if i as usize == n {
            self.edges[n] = Some(Edge { a, b, ..like });
        }
        i
    }
    fn drop_edge(&mut self, i: u32) {
        if let Some(e) = self.edges.take(i as usize) {
            Arc::make_mut(&mut self.lookup).remove(&key(e.a, e.b));
        }
    }
    fn split_edge(&mut self, i: u32, v: u32) {
        let at = self.v(v);
        let some = match self.near(at, at) {
            Some(n) => n.faces.clone(),
            None => self.faces().map(|f| f.0).collect(),
        };
        self.split_edge_of(i, v, &some);
    }
    /// The same when it is known which faces may be beside the edge.
    fn split_edge_of(&mut self, i: u32, v: u32, faces: &[u32]) {
        let Some(&e) = self.edge(i) else { return };
        self.drop_edge(i);
        self.add_edge_like(e.a, v, e);
        self.add_edge_like(v, e.b, e);
        let k = key(e.a, e.b);
        let along = |l: &Vec<u32>, j: usize| key(l[j], l[(j + 1) % l.len()]) == k;
        for &f in faces {
            if !self.face(f).is_some_and(|f| f.loops.iter().any(|l| l.contains(&k.0) && (0..l.len()).any(|j| along(l, j)))) {
                continue;
            }
            for l in self.faces.get_mut(f as usize).into_iter().flat_map(|f| &mut f.loops) {
                let mut j = 0;
                while j < l.len() {
                    if along(l, j) {
                        l.insert(j + 1, v);
                        j += 1;
                    }
                    j += 1;
                }
            }
        }
    }

    /// Adds a segment, splitting it and everything it touches. Returns the edges along it.
    fn insert_segment(&mut self, a: DVec3, b: DVec3, soft: bool, curve: bool) -> Vec<u32> {
        if a.distance(b) < EPS {
            return vec![];
        }
        let (va, vb) = (self.add_vertex(a), self.add_vertex(b));
        if va == vb {
            return vec![];
        }
        let (a, b) = (self.v(va), self.v(vb));
        let (d, len) = (b - a, a.distance(b));
        let (lo, hi) = (a.min(b) - EPS, a.max(b) + EPS);
        let mut cuts = vec![(0.0, va), (1.0, vb)];
        let (from, to) = (a.min(b), a.max(b));
        for (i, p) in self.verts_near(from, to) {
            if i == va || i == vb || p.cmplt(lo).any() || p.cmpgt(hi).any() {
                continue;
            }
            let t = (p - a).dot(d) / (len * len);
            if t > 0.0 && t < 1.0 && (a + d * t).distance(p) < EPS {
                cuts.push((t, i));
            }
        }
        let mut cross = vec![];
        for (i, e) in self.edges_near(from, to) {
            let (p, q) = (self.v(e.a), self.v(e.b));
            if p.max(q).cmplt(lo).any() || p.min(q).cmpgt(hi).any() {
                continue;
            }
            let Some((s, t)) = segment_cross(a, b, p, q) else { continue };
            let (es, et) = (EPS / len, EPS / p.distance(q));
            let (x, y) = (a + d * s, p + (q - p) * t);
            if s > es && s < 1.0 - es && t > et && t < 1.0 - et && x.distance(y) < EPS {
                cross.push((s, i, y));
            }
        }
        for (s, e, p) in cross {
            // A previous cut may already have produced this vertex.
            let v = match cuts.iter().find(|c| self.v(c.1).distance(p) < EPS) {
                Some(c) => c.1,
                None => {
                    let v = self.push_vertex(p);
                    cuts.push((s, v));
                    v
                }
            };
            self.split_edge(e, v);
        }
        cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
        cuts.windows(2).filter(|w| w[0].1 != w[1].1).map(|w| self.add_edge(w[0].1, w[1].1, soft, curve)).collect()
    }

    // ---- region tracing ---------------------------------------------------

    /// Recomputes the faces of one plane. A region becomes a face when it lay in
    /// an old face XOR in a patch, or when it is bounded by one of `fresh`.
    fn replan(&mut self, plane: &Plane, fresh: &HashSet<u32>, patches: &[Patch]) {
        self.replan_over(plane, fresh, patches, &Marks::default());
    }
    /// Like `replan`, but a patch turns the faces in `sheets` into its own surface
    /// instead of toggling them off.
    fn replan_over(&mut self, plane: &Plane, fresh: &HashSet<u32>, patches: &[Patch], sheets: &Marks) {
        let basis = plane.basis();
        let mut on = Marks::none(self.verts.len());
        self.verts().filter(|(_, p)| plane.contains(*p)).for_each(|(i, _)| _ = on.insert(i));
        let segs: Vec<(u32, u32)> =
            self.edges().filter(|(_, e)| on.contains(&e.a) && on.contains(&e.b)).map(|(_, e)| (e.a, e.b)).collect();
        let old: Vec<u32> = self.faces().filter(|(_, f)| f.loops[0].iter().all(|v| on.contains(v))).map(|(i, _)| i).collect();
        if segs.len() < 3 && old.is_empty() {
            return;
        }
        let pos = |v: u32| basis.to2(self.v(v));
        let regions = trace(&segs, pos);

        struct Old {
            id: u32,
            loops: Vec<Vec<DVec2>>,
            key: Vec<(u32, u32)>,
        }
        // By sides, not corners: a cut from a hole to the rim changes the face but not its corners.
        let loop_key = |l: &[Vec<u32>]| {
            let mut k: Vec<(u32, u32)> = l.iter().flat_map(|l| (0..l.len()).map(|i| key(l[i], l[(i + 1) % l.len()]))).collect();
            k.sort_unstable();
            k
        };
        let olds: Vec<Old> = old
            .iter()
            .map(|&id| {
                let f = self.face(id).unwrap();
                Old { id, loops: self.loops2(f, &basis), key: loop_key(&f.loops) }
            })
            .collect();
        let patches2: Vec<Vec<Vec<DVec2>>> = patches
            .iter()
            .map(|p| p.loops.iter().map(|l| l.iter().map(|&q| basis.to2(q)).collect()).collect())
            .collect();

        let around = |l: &[Vec<DVec2>]| {
            let (lo, hi) = l.iter().flatten().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |b, p| (b.0.min(*p), b.1.max(*p)));
            (lo.extend(-EPS) - EPS, hi.extend(EPS) + EPS)
        };
        // In the same order as the lists themselves.
        let old_at = Boxes::new(olds.iter().map(|o| around(&o.loops)).collect());
        let patch_at = Boxes::new(patches2.iter().map(|l| around(l)).collect());
        let mut found = vec![];

        let mut keep = HashSet::new();
        let mut made = vec![];
        for loops in regions {
            let l2: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| pos(v)).collect()).collect();
            let Some(p) = interior_point(&l2) else { continue };
            let holds = |l: &[Vec<DVec2>]| inside(p, l.iter().map(|l| &l[..]));
            let p3 = p.extend(0.0);
            old_at.touching(p3, p3, &mut found);
            let was = found.iter().map(|i| &olds[*i as usize]).find(|o| holds(&o.loops));
            patch_at.touching(p3, p3, &mut found);
            let patch = found.iter().map(|i| *i as usize).find(|i| holds(&patches2[*i])).map(|i| &patches[i]);
            let (mut n, color, hidden, tag) = match (was, patch) {
                (Some(o), Some(p)) if !p.union => {
                    if !sheets.contains(&o.id) {
                        continue;
                    }
                    let old = self.face(o.id).unwrap();
                    (p.n, p.color.or(if old.n.dot(p.n) < 0.0 { old.color.turned() } else { old.color }), 0, self.ink)
                }
                (Some(o), _) => {
                    if !keep.contains(&o.id) && o.key == loop_key(&loops) {
                        keep.insert(o.id);
                        continue;
                    }
                    let f = self.face(o.id).unwrap();
                    (f.n, f.color, f.hidden, f.tag)
                }
                (None, Some(p)) => (p.n, p.color, 0, self.ink),
                (None, None) => {
                    let l = &loops[0];
                    let touches = (0..l.len()).any(|i| fresh.contains(&self.lookup[&key(l[i], l[(i + 1) % l.len()])]));
                    if !touches {
                        continue;
                    }
                    // Fresh faces look up when they can.
                    let up = if plane.n.z.abs() > 1e-6 { plane.n.z } else { -plane.n.y - plane.n.x * 1e-3 };
                    (if up < 0.0 { -plane.n } else { plane.n }, Paints::default(), 0, self.ink)
                }
            };
            let mut loops = loops;
            if n.dot(plane.n) < 0.0 {
                loops.iter_mut().for_each(|l| l.reverse());
                n = -plane.n;
            } else {
                n = plane.n;
            }
            made.push(Face { loops, n, color, hidden, tag });
        }
        for o in old {
            if !keep.contains(&o) {
                self.faces[o as usize] = None;
            }
        }
        for f in made {
            let i = self.faces.push(f);
            self.near.iter_mut().for_each(|n| n.faces.push(i));
        }
    }

    fn sweep_orphans(&mut self) {
        let mut used = Marks::none(self.verts.len());
        for (_, e) in self.edges() {
            used.insert(e.a);
            used.insert(e.b);
        }
        let bare: Vec<u32> = self.verts().map(|v| v.0).filter(|v| !used.contains(v)).collect();
        for v in bare {
            self.verts[v as usize] = None;
        }
        self.verts.trim();
        self.edges.trim();
        self.faces.trim();
        // Numbers may be given out again.
        self.near = None;
    }

    // ---- moving geometry between models -----------------------------------

    /// Copies faces (with their edges) and loose edges into a new model.
    pub fn extract(&self, faces: &HashSet<u32>, edges: &HashSet<u32>) -> Model {
        let mut out = Model::default();
        let mut ids: HashMap<u32, u32> = HashMap::new();
        let mut all = edges.clone();
        all.extend(faces.iter().flat_map(|&f| self.edges_of_face(f)));
        // Keep the original order so the result does not depend on hashing.
        for (_, e) in self.edges().filter(|(i, _)| all.contains(i)) {
            let [a, b] = [e.a, e.b].map(|v| *ids.entry(v).or_insert_with(|| out.push_vertex(self.v(v))));
            out.add_edge_like(a, b, *e);
        }
        for (_, f) in self.faces().filter(|(i, _)| faces.contains(i)) {
            let loops = f.loops.iter().map(|l| l.iter().map(|v| ids[v]).collect()).collect();
            out.faces.push(Face { loops, ..f.clone() });
        }
        out
    }

    /// Like `extract`, but removes the originals. Edges still bounding other faces stay.
    pub fn detach(&mut self, faces: &HashSet<u32>, edges: &HashSet<u32>) -> Model {
        let out = self.extract(faces, edges);
        let mut all = edges.clone();
        all.extend(faces.iter().flat_map(|&f| self.edges_of_face(f)));
        for &f in faces {
            self.faces[f as usize] = None;
        }
        let used = self.edge_faces();
        all.retain(|e| !used.contains_key(e));
        self.erase_edges(&all);
        out
    }

    /// Merges a transformed copy of another model in, splitting and joining wherever the two touch.
    pub fn append(&mut self, other: &Model, xf: &DAffine3) {
        // What it brings has tags of its own, or none.
        let ink = std::mem::take(&mut self.ink);
        self.add_all(other, xf);
        self.ink = ink;
    }
    fn add_all(&mut self, other: &Model, xf: &DAffine3) {
        let mut other = other.clone();
        let all: HashSet<u32> = other.verts().map(|v| v.0).collect();
        other.transform(&all, xf);
        // Its curves must not run into ours.
        other.renumber_curves(self.next_group());
        let Some((lo, hi)) = other.bounds().map(|(a, b)| (a - EPS, b + EPS)) else { return };
        let apart = self.bounds().is_none_or(|(a, b)| a.cmpgt(hi).any() || b.cmplt(lo).any());
        if apart {
            let base = self.verts.len() as u32;
            self.verts.extend(&other.verts);
            for (_, e) in other.edges() {
                self.add_edge_like(e.a + base, e.b + base, *e);
            }
            for (_, f) in other.faces() {
                let loops = f.loops.iter().map(|l| l.iter().map(|v| v + base).collect()).collect();
                self.faces.push(Face { loops, ..f.clone() });
            }
            self.sweep_orphans();
            return;
        }
        let used = other.edge_faces();
        let mut loose = vec![];
        self.within((lo, hi), |m| {
            for (i, e) in other.edges() {
                let (a, b) = (other.v(e.a), other.v(e.b));
                if used.contains_key(&i) {
                    let n = m.edges.len() as u32;
                    let along = m.with_pen(e.group, |m| m.insert_segment(a, b, e.soft, e.curve));
                    m.mark_edges(along.into_iter().filter(|i| *i >= n), e);
                } else {
                    loose.push((a, b, *e));
                }
            }
        });
        for (_, f) in other.faces() {
            let loops = other.loops3(f);
            let pl = Plane::new(loops[0][0], f.n);
            let within = interior_point(&other.loops2(f, &pl.basis())).filter(|_| f.hidden > 0 || f.tag > 0);
            let n = self.faces.len();
            self.replan(&pl, &HashSet::new(), &[Patch { loops, n: f.n, color: f.color, union: true }]);
            if let Some(p) = within {
                let b = pl.basis();
                let of = |g: &Face| pl.contains(self.v(g.loops[0][0])) && inside(p, self.loops2(g, &b).iter().map(|l| &l[..]));
                let made = (n..self.faces.len()).find(|&i| self.faces.get(i).is_some_and(of));
                made.and_then(|i| self.faces.get_mut(i)).into_iter().for_each(|g| (g.hidden, g.tag) = (f.hidden, f.tag));
            }
        }
        for (a, b, e) in loose {
            let n = self.edges.len() as u32;
            self.with_pen(e.group, |m| m.draw(&[(a, b)], e.curve));
            let along = self.edges().filter(|(i, x)| *i >= n && on_segment((self.v(x.a) + self.v(x.b)) * 0.5, a, b));
            let along: Vec<u32> = along.map(|x| x.0).collect();
            self.mark_edges(along, &e);
        }
    }

    // ---- user operations --------------------------------------------------

    /// Draws connected or loose segments; closed coplanar loops become faces.
    /// With `curve` they are one curve.
    pub fn draw(&mut self, segs: &[(DVec3, DVec3)], curve: bool) {
        if curve && self.pen == 0 {
            let g = self.next_group();
            return self.with_pen(g, |m| m.draw(segs, curve));
        }
        let all = segs.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, s| (b.0.min(s.0.min(s.1)), b.1.max(s.0.max(s.1))));
        let mut placed = vec![];
        let mut insert = |m: &mut Self| {
            for &(a, b) in segs {
                placed.extend(m.insert_segment(a, b, false, curve));
            }
        };
        if segs.len() > 1 { self.within(all, insert) } else { insert(self) }
        if placed.is_empty() {
            return;
        }
        // Later segments may have split earlier ones: resolve again by position.
        let fresh: HashSet<u32> = self.edges_on(segs).collect();
        // In a fixed order, so that the same work always gives the same numbers.
        let mut order: Vec<u32> = fresh.iter().copied().collect();
        order.sort_unstable();
        let mut at: Map<u32, Vec<u32>> = Map::default();
        for &i in &order {
            let e = self.edge(i).unwrap();
            at.entry(e.a).or_default();
            at.entry(e.b).or_default();
        }
        for (_, e) in self.edges() {
            for (p, q) in [(e.a, e.b), (e.b, e.a)] {
                if let Some(l) = at.get_mut(&p) {
                    l.push(q);
                }
            }
        }
        let mut planes: Vec<Plane> = vec![];
        for &i in &order {
            let e = *self.edge(i).unwrap();
            for (p, q) in [(e.a, e.b), (e.b, e.a)] {
                let (o, d) = (self.v(p), (self.v(q) - self.v(p)).normalize());
                for &w in &at[&p] {
                    let n = d.cross((self.v(w) - o).normalize());
                    if n.length() > 1e-6 {
                        let pl = Plane::new(o, n);
                        if !planes.iter().any(|x| x.same(&pl)) {
                            planes.push(pl);
                        }
                    }
                }
            }
        }
        for pl in planes {
            self.replan(&pl, &fresh, &[]);
        }
    }

    /// Draws a closed outline that is one entity like a curve, but whose corners stay sharp.
    pub fn draw_polygon(&mut self, segs: &[(DVec3, DVec3)]) {
        let g = self.next_group();
        self.with_pen(g, |m| m.draw(segs, false));
    }

    /// Removes edges. Coplanar neighbours merge, other adjacent faces disappear.
    pub fn erase_edges(&mut self, ids: &HashSet<u32>) {
        if ids.is_empty() {
            return self.sweep_orphans();
        }
        let mut dead = HashSet::new();
        let mut planes: Vec<Plane> = vec![];
        let mut order: Vec<u32> = ids.iter().copied().collect();
        order.sort_unstable();
        let ef = self.faces_beside(&order);
        for e in &order {
            let fs = &ef[e];
            for (i, &f) in fs.iter().enumerate() {
                let p = self.plane(self.face(f).unwrap());
                let twin = fs.iter().enumerate().any(|(j, &g)| {
                    j != i && self.face(g).unwrap().loops[0].iter().all(|&v| p.contains(self.v(v)))
                });
                if !twin {
                    dead.insert(f);
                } else if !planes.iter().any(|q| q.same(&p)) {
                    planes.push(p);
                }
            }
        }
        for f in dead {
            self.faces[f as usize] = None;
        }
        for &e in ids {
            self.drop_edge(e);
        }
        for p in planes {
            self.replan(&p, &HashSet::new(), &[]);
        }
        self.sweep_orphans();
    }

    pub fn erase_faces(&mut self, ids: impl IntoIterator<Item = u32>) {
        for i in ids {
            self.faces.take(i as usize);
        }
        self.sweep_orphans();
    }

    /// Paints both sides of a face.
    #[cfg(test)]
    pub fn paint(&mut self, id: u32, color: Option<Paint>) {
        if let Some(f) = self.faces.get_mut(id as usize) {
            f.color = color.into();
        }
    }
    pub fn paint_side(&mut self, id: u32, back: bool, color: Option<Paint>) {
        if let Some(f) = self.faces.get_mut(id as usize) {
            *f.color.on_mut(back) = color;
        }
    }

    pub fn reverse(&mut self, id: u32) {
        if let Some(f) = self.faces.get_mut(id as usize) {
            f.n = -f.n;
            f.loops.iter_mut().for_each(|l| l.reverse());
        }
    }
    /// The same, with each side keeping its looks.
    fn turn(&mut self, id: u32) {
        self.reverse(id);
        if let Some(f) = self.faces.get_mut(id as usize) {
            f.color = f.color.turned();
        }
    }

    /// Removes those vertices that merely subdivide a straight edge.
    fn dissolve(&mut self, all: &HashSet<u32>) {
        let tracked = Marks::of(self.verts.len(), all);
        let mut at: Map<u32, Vec<u32>> = all.iter().filter(|v| self.has_vertex(**v)).map(|v| (*v, vec![])).collect();
        for (i, e) in self.edges() {
            for v in [e.a, e.b].iter().filter(|v| tracked.contains(v)) {
                at.entry(*v).or_default().push(i);
            }
        }
        let mut faces: Map<u32, Vec<u32>> = Map::default();
        for (i, f) in self.faces() {
            for v in f.loops.iter().flatten().filter(|v| tracked.contains(v)) {
                faces.entry(*v).or_default().push(i);
            }
        }
        let mut order: Vec<u32> = at.keys().copied().collect();
        order.sort_unstable();
        for v in order {
            let [i, j] = at[&v][..] else { continue };
            let (Some(&x), Some(&y)) = (self.edge(i), self.edge(j)) else { continue };
            let (a, b) = (x.a ^ x.b ^ v, y.a ^ y.b ^ v);
            let (p, q, m) = (self.v(a), self.v(b), self.v(v));
            let straight = (p - m).normalize().dot((q - m).normalize()) < -1.0 + 1e-10;
            let alike = (x.soft, x.curve, x.group, x.hidden, x.tag) == (y.soft, y.curve, y.group, y.hidden, y.tag);
            if !straight || !alike || self.lookup.contains_key(&key(a, b)) {
                continue;
            }
            self.drop_edge(i);
            self.drop_edge(j);
            let new = self.add_edge_like(a, b, x);
            for (w, old) in [(a, i), (b, j)] {
                at.get_mut(&w).into_iter().flatten().filter(|e| **e == old).for_each(|e| *e = new);
            }
            for &f in faces.get(&v).into_iter().flatten() {
                self.faces.get_mut(f as usize).into_iter().flat_map(|f| &mut f.loops).for_each(|l| l.retain(|&w| w != v));
            }
            self.verts[v as usize] = None;
        }
    }
    /// Edges whose middle lies on one of the segments.
    fn edges_on<'a>(&'a self, segs: &'a [(DVec3, DVec3)]) -> impl Iterator<Item = u32> + 'a {
        let (lo, hi) = segs.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, s| (b.0.min(s.0.min(s.1)), b.1.max(s.0.max(s.1))));
        let (lo, hi) = (lo - 4.0 * EPS, hi + 4.0 * EPS);
        let on = move |e: &Edge| {
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            m.cmpge(lo).all() && m.cmple(hi).all() && segs.iter().any(|&(a, b)| on_segment(m, a, b))
        };
        self.edges().filter(move |x| on(x.1)).map(|x| x.0)
    }

    /// Scaling down can bring moved vertices together; adds those to `remap`.
    fn weld_shrunk(&self, held: &Marks, remap: &mut Map<u32, u32>) {
        let mut at: Vec<(DVec3, u32)> = self.verts().filter(|v| held.contains(&v.0)).map(|(i, p)| (p, i)).collect();
        at.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.1.cmp(&b.1)));
        let spots = Spots::new(EPS, at.iter().map(|a| a.0));
        for (k, &(p, i)) in at.iter().enumerate() {
            if remap.contains_key(&i) {
                continue;
            }
            spots.around(p, |l| {
                if l > k as u32 {
                    remap.entry(at[l as usize].1).or_insert(i);
                }
            });
        }
    }
    pub fn translate(&mut self, ids: &HashSet<u32>, delta: DVec3) {
        self.transform(ids, &DAffine3::from_translation(delta));
    }
    /// Moves vertices, welding them where they land, folding faces that stop being flat
    /// and joining those that come to lie on each other.
    pub fn transform(&mut self, ids: &HashSet<u32>, xf: &DAffine3) {
        let welded = self.drag(ids, xf);
        self.settle(ids, &welded);
        self.sweep_orphans();
    }
    /// `transform` without the joining, for previews: what the pointer snaps to must not
    /// come and go with the result. Returns the vertices others were welded to.
    pub fn drag(&mut self, ids: &HashSet<u32>, xf: &DAffine3) -> HashSet<u32> {
        let held = Marks::of(self.verts.len(), ids);
        self.verts.change(|i, _| held.contains(&i), |_, p| *p = xf.transform_point3(*p));
        let whole = |f: &Face| f.loops.iter().flatten().all(|v| held.contains(v));
        self.faces.change(|_, f| f.color.any().any(|c| c.uv().is_some()) && whole(f), |_, f| f.color = f.color.map(|c| Some(c.moved(xf))));
        if mirrored(xf) {
            // Contours run around the outward normal; mirroring turns them the other way.
            self.faces.change(|_, f| whole(f), |_, f| f.loops.iter_mut().for_each(|l| l.reverse()));
        }
        // Weld.
        let (lo, hi) = held.iter().filter_map(|i| self.verts.get(i as usize)).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, p| (b.0.min(*p), b.1.max(*p)));
        let (lo, hi) = (lo - EPS, hi + EPS);
        let still: Vec<(u32, DVec3)> =
            self.verts().filter(|(i, p)| p.cmpge(lo).all() && p.cmple(hi).all() && !held.contains(i)).collect();
        let mut remap: Map<u32, u32> = Map::default();
        if !still.is_empty() {
            let spots = Spots::new(EPS, still.iter().map(|s| s.1));
            for i in held.iter() {
                let Some(p) = self.verts.get(i as usize) else { continue };
                let mut first = u32::MAX;
                spots.around(*p, |k| first = first.min(k));
                if let Some(s) = still.get(first as usize) {
                    remap.insert(i, s.0);
                }
            }
        }
        if !xf.matrix3.abs_diff_eq(DMat3::IDENTITY, 0.0) {
            self.weld_shrunk(&held, &mut remap);
        }
        if !remap.is_empty() {
            self.merge(&remap);
        }
        // Refresh normals; fold what is no longer planar.
        let met = Marks::of(self.verts.len(), remap.values());
        for i in 0..self.faces.len() {
            let Some(f) = self.faces.get(i) else { continue };
            if !f.loops.iter().flatten().any(|v| held.contains(v) || met.contains(v)) {
                continue;
            }
            let n = self.newell(&f.loops[0]);
            if n.length() < 1e-10 {
                self.faces[i] = None;
                continue;
            }
            let n = n.normalize();
            let pl = Plane::new(self.v(f.loops[0][0]), n);
            if f.loops.iter().flatten().all(|&v| pl.contains(self.v(v))) {
                // A hole mirrored without the rest of its face still runs against the contour.
                let wrong: Vec<usize> = (1..f.loops.len()).filter(|k| self.newell(&f.loops[*k]).dot(n) > 0.0).collect();
                if !wrong.is_empty() {
                    let f = self.faces.get_mut(i).unwrap();
                    f.n = n;
                    wrong.into_iter().for_each(|k| f.loops[k].reverse());
                } else if f.n != n {
                    // Which faces there are beside each edge stays as it was.
                    self.faces.touch_up(i, |f| f.n = n);
                }
                continue;
            }
            let Some(f) = self.faces.take(i) else { continue };
            for t in self.triangles(&Face { n, ..f.clone() }) {
                let m = self.newell(&t);
                if m.length() < 1e-10 {
                    continue;
                }
                for k in 0..3 {
                    self.add_edge(t[k], t[(k + 1) % 3], false, false);
                }
                self.faces.push(Face { loops: vec![t.to_vec()], n: m.normalize(), color: f.color, hidden: f.hidden, tag: f.tag });
            }
        }
        self.sweep_orphans();
        self.welded.extend(&remap);
        remap.into_values().collect()
    }
    /// `geom::newell` of a contour.
    fn newell(&self, l: &[u32]) -> DVec3 {
        let o = self.v(l[0]);
        let mut a = o;
        let mut sum = DVec3::ZERO;
        for &v in &l[1..] {
            let b = self.v(v);
            sum += (a - o).cross(b - o);
            a = b;
        }
        sum + (a - o).cross(o - o)
    }
    /// Puts other vertices in the place of some, with all that this joins or makes vanish.
    fn merge(&mut self, remap: &Map<u32, u32>) {
        let r = |v: u32| remap.get(&v).copied().unwrap_or(v);
        let old = std::mem::take(&mut self.edges);
        self.lookup = Arc::new(Map::with_capacity_and_hasher(old.len(), Default::default()));
        for (_, e) in old.live() {
            let (a, b) = (r(e.a), r(e.b));
            if a != b {
                self.add_edge_like(a, b, *e);
            }
        }
        let gone = Marks::of(self.verts.len(), remap.keys());
        self.faces.change(
            |_, f| f.loops.iter().flatten().any(|v| gone.contains(v)),
            |_, f| {
                for l in &mut f.loops {
                    l.iter_mut().for_each(|v| *v = r(*v));
                    l.dedup();
                    while l.len() > 1 && l[0] == l[l.len() - 1] {
                        l.pop();
                    }
                }
            },
        );
        let flat: Vec<u32> = self.faces().filter(|(_, f)| f.loops[0].len() < 3).map(|f| f.0).collect();
        for i in flat {
            self.faces.take(i as usize);
        }
        self.faces.change(|_, f| f.loops.iter().any(|l| l.len() < 3), |_, f| f.loops.retain(|l| l.len() > 2));
    }

}

fn on_segment(p: DVec3, a: DVec3, b: DVec3) -> bool {
    let d = b - a;
    let l = d.length_squared();
    if l < EPS * EPS {
        return false;
    }
    let t = (p - a).dot(d) / l;
    (0.0..=1.0).contains(&t) && (a + d * t).distance_squared(p) < 4.0 * EPS * EPS
}

/// Bounded regions of a planar straight-line graph: outer contour CCW, then holes CW.
pub fn trace(segs: &[(u32, u32)], pos: impl Fn(u32) -> DVec2) -> Vec<Vec<Vec<u32>>> {
    // Compact ids.
    let mut ids: Vec<u32> = segs.iter().flat_map(|s| [s.0, s.1]).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut ix = vec![0; ids.last().map_or(0, |v| *v as usize + 1)];
    ids.iter().enumerate().for_each(|(i, v)| ix[*v as usize] = i);
    let pts: Vec<DVec2> = ids.iter().map(|&v| pos(v)).collect();
    let mut adj: Vec<Vec<usize>> = vec![vec![]; ids.len()];
    for &(a, b) in segs {
        let (a, b) = (ix[a as usize], ix[b as usize]);
        adj[a].push(b);
        adj[b].push(a);
    }
    strip_bridges(&mut adj);
    for (v, l) in adj.iter_mut().enumerate() {
        let ang = |w: usize| (pts[w] - pts[v]).to_angle();
        l.sort_by(|&x, &y| ang(x).total_cmp(&ang(y)));
    }
    // Components of what is left.
    let mut comp = vec![usize::MAX; ids.len()];
    for s in 0..ids.len() {
        if comp[s] != usize::MAX {
            continue;
        }
        let mut todo = vec![s];
        comp[s] = s;
        while let Some(v) = todo.pop() {
            for &w in &adj[v] {
                if comp[w] == usize::MAX {
                    comp[w] = s;
                    todo.push(w);
                }
            }
        }
    }
    // Walk every half-edge once, always taking the leftmost turn.
    let mut first = vec![0; ids.len() + 1];
    (0..ids.len()).for_each(|a| first[a + 1] = first[a] + adj[a].len());
    let mut seen = vec![false; first[ids.len()]];
    let (mut solid, mut voids) = (vec![], vec![]);
    for a in 0..ids.len() {
        for i in 0..adj[a].len() {
            if seen[first[a] + i] {
                continue;
            }
            let (mut u, mut i, mut cyc) = (a, i, vec![]);
            while !std::mem::replace(&mut seen[first[u] + i], true) {
                cyc.push(u);
                let v = adj[u][i];
                let l = &adj[v];
                let k = l.iter().position(|&w| w == u).unwrap();
                (u, i) = (v, (k + l.len() - 1) % l.len());
            }
            let p: Vec<DVec2> = cyc.iter().map(|&i| pts[i]).collect();
            let area = area2(&p);
            if area > 1e-10 {
                solid.push((area, comp[a], p, vec![cyc]));
            } else if area < -1e-10 {
                voids.push((comp[a], cyc));
            }
        }
    }
    let around = |l: &[DVec2]| {
        let (lo, hi) = l.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |b, p| (b.0.min(*p), b.1.max(*p)));
        (lo.extend(0.0) - EPS, hi.extend(0.0) + EPS)
    };
    let at = Boxes::new(solid.iter().map(|s: &(f64, usize, Vec<DVec2>, Vec<Vec<usize>>)| around(&s.2)).collect());
    let mut found = vec![];
    for (c, cyc) in voids {
        let p = pts[cyc[0]];
        at.touching(p.extend(0.0), p.extend(0.0), &mut found);
        let hosts = found.iter().map(|i| *i as usize).filter(|&i| solid[i].1 != c && inside(p, [&solid[i].2[..]]));
        if let Some(h) = hosts.min_by(|&a, &b| solid[a].0.total_cmp(&solid[b].0)) {
            solid[h].3.push(cyc);
        }
    }
    solid
        .into_iter()
        .map(|s| s.3.into_iter().map(|l| l.into_iter().map(|i| ids[i]).collect()).collect())
        .collect()
}

/// Removes edges that are on no cycle (iterative Tarjan).
fn strip_bridges(adj: &mut [Vec<usize>]) {
    let n = adj.len();
    let (mut num, mut low, mut t) = (vec![0usize; n], vec![0usize; n], 0);
    let mut bridges = vec![];
    for s in 0..n {
        if num[s] != 0 {
            continue;
        }
        t += 1;
        (num[s], low[s]) = (t, t);
        let mut stack = vec![(s, usize::MAX, 0usize)];
        while let Some(&mut (v, parent, ref mut i)) = stack.last_mut() {
            if let Some(&w) = adj[v].get(*i) {
                *i += 1;
                if w == parent {
                    continue;
                }
                if num[w] == 0 {
                    t += 1;
                    (num[w], low[w]) = (t, t);
                    stack.push((w, v, 0));
                } else {
                    low[v] = low[v].min(num[w]);
                }
            } else {
                stack.pop();
                if parent != usize::MAX {
                    low[parent] = low[parent].min(low[v]);
                    if low[v] > num[parent] {
                        bridges.push((parent, v));
                    }
                }
            }
        }
    }
    for (a, b) in bridges {
        adj[a].retain(|&x| x != b);
        adj[b].retain(|&x| x != a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn p(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }
    pub(super) fn ring(m: &mut Model, pts: &[DVec3], curve: bool) {
        let s: Vec<_> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
        m.draw(&s, curve);
    }
    pub(super) fn rect(m: &mut Model, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) {
        ring(m, &[p(x0, y0, z), p(x1, y0, z), p(x1, y1, z), p(x0, y1, z)], false);
    }
    /// Face hit when looking from `from` towards `to`.
    pub(super) fn look(m: &Model, from: DVec3, to: DVec3) -> u32 {
        m.raycast(&Ray { o: from, d: (to - from).normalize() }).expect("a face").1
    }
    pub(super) fn count(m: &Model) -> (usize, usize, usize) {
        (m.verts().count(), m.edges().count(), m.faces().count())
    }
    /// Closed, and every edge is walked once in each direction (consistent, outward normals).
    pub(super) fn solid(m: &Model, vol: f64) {
        let v = m.volume().expect("closed solid");
        assert!((v - vol).abs() < 1e-6, "volume {v}, expected {vol}");
        let mut dir = HashSet::new();
        for (_, f) in m.faces() {
            for l in &f.loops {
                for i in 0..l.len() {
                    assert!(dir.insert((l[i], l[(i + 1) % l.len()])), "inconsistent orientation");
                }
            }
        }
        let six: f64 = m
            .faces()
            .flat_map(|(_, f)| m.triangles(f))
            .map(|t| m.v(t[0]).dot(m.v(t[1]).cross(m.v(t[2]))))
            .sum();
        assert!(six > 0.0, "normals point inward");
    }
    pub(super) fn cube() -> Model {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0).unwrap();
        m
    }
    pub(super) const TOP: DVec3 = DVec3::new(1.03, 0.98, 9.0);

    #[test]
    fn closed_loop_makes_a_face() {
        let mut m = Model::default();
        m.draw(&[(p(0., 0., 0.), p(1., 0., 0.))], false);
        m.draw(&[(p(1., 0., 0.), p(1., 1., 0.))], false);
        assert_eq!(count(&m).2, 0);
        m.draw(&[(p(1., 1., 0.), p(0., 0., 0.))], false);
        assert_eq!(count(&m), (3, 3, 1));
        assert!(m.faces().next().unwrap().1.n.z > 0.0);
    }

    #[test]
    fn line_splits_face_and_erasing_heals_it() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        m.draw(&[(p(1., 0., 0.), p(1., 2., 0.))], false);
        assert_eq!(count(&m), (6, 7, 2));
        let mid = m.edges().find(|(_, e)| m.v(e.a).x == 1. && m.v(e.b).x == 1.).unwrap().0;
        m.erase_edges(&HashSet::from([mid]));
        assert_eq!(count(&m).2, 1);
        assert!((m.area(m.faces().next().unwrap().1) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn overlapping_rects_split_at_crossings() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        rect(&mut m, 1., 1., 3., 3., 0.);
        assert_eq!(count(&m), (10, 12, 3));
        let a: f64 = m.faces().map(|(_, f)| m.area(f)).sum();
        assert!((a - 7.0).abs() < 1e-9);
    }

    #[test]
    fn rect_inside_face_makes_hole() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 4., 4., 0.);
        rect(&mut m, 1., 1., 2., 2., 0.);
        assert_eq!(count(&m).2, 2);
        let mut areas: Vec<f64> = m.faces().map(|(_, f)| m.area(f)).collect();
        areas.sort_by(f64::total_cmp);
        assert!((areas[0] - 1.0).abs() < 1e-9 && (areas[1] - 15.0).abs() < 1e-9);
    }

    #[test]
    fn deleted_face_stays_deleted() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.erase_faces([f]);
        rect(&mut m, 5., 5., 6., 6., 0.);
        assert_eq!(count(&m).2, 1);
    }

    #[test]
    fn pull_makes_box_both_ways() {
        solid(&cube(), 8.0);
        assert_eq!(count(&cube()), (8, 12, 6));
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, -1.0).unwrap();
        solid(&m, 4.0);
    }

    #[test]
    fn pulling_again_extends_walls() {
        let mut m = cube();
        let t = look(&m, TOP, p(1., 1., 0.));
        let t = m.push_pull(t, 1.0).unwrap();
        assert_eq!(count(&m), (8, 12, 6));
        solid(&m, 12.0);
        m.push_pull(t, -2.0).unwrap();
        assert_eq!(count(&m), (8, 12, 6));
        solid(&m, 4.0);
    }

    #[test]
    fn pocket_hole_notch_and_boss() {
        let mut m = cube();
        rect(&mut m, 0.5, 0.5, 1.5, 1.5, 2.);
        let t = look(&m, TOP, p(1., 1., 0.));
        let mut boss = m.clone();
        boss.push_pull(t, 1.0).unwrap();
        solid(&boss, 9.0);
        let mut pocket = m.clone();
        pocket.push_pull(t, -1.0).unwrap();
        solid(&pocket, 7.0);
        // Further than the far side: clamps and cuts through.
        m.push_pull(t, -5.0);
        solid(&m, 6.0);
        assert_eq!(count(&m).2, 10);

        let mut n = cube();
        rect(&mut n, 0., 0., 1., 1., 2.);
        let t = look(&n, p(0.4, 0.45, 9.), p(0.4, 0.45, 0.));
        n.push_pull(t, -1.0).unwrap();
        solid(&n, 7.0);
        assert_eq!(count(&n), (14, 21, 9));
    }

    #[test]
    fn cylinder_has_soft_sides() {
        let mut m = Model::default();
        let k = 24;
        let pts: Vec<_> = (0..k)
            .map(|i| {
                let a = i as f64 / k as f64 * std::f64::consts::TAU;
                p(a.cos(), a.sin(), 0.)
            })
            .collect();
        ring(&mut m, &pts, true);
        let f = m.faces().next().unwrap().0;
        let area = m.area(m.face(f).unwrap());
        m.push_pull(f, 3.0).unwrap();
        solid(&m, area * 3.0);
        assert_eq!(m.edges().filter(|(_, e)| e.soft).count(), k);
    }

    #[test]
    fn hole_in_vertical_wall() {
        let mut m = cube();
        ring(&mut m, &[p(0.5, 0., 0.5), p(1.5, 0., 0.5), p(1.5, 0., 1.5), p(0.5, 0., 1.5)], false);
        let w = look(&m, p(1.03, -9., 0.98), p(1.03, 0., 0.98));
        m.push_pull(w, -2.0);
        solid(&m, 6.0);
    }

    #[test]
    fn erasing_box_edge_removes_two_faces() {
        let mut m = cube();
        let e = m.edges().next().unwrap().0;
        m.erase_edges(&HashSet::from([e]));
        assert_eq!(count(&m).2, 4);
    }

    #[test]
    fn moving_ridge_makes_roof() {
        let mut m = cube();
        m.draw(&[(p(1., 0., 2.), p(1., 2., 2.))], false);
        let ids: HashSet<u32> = m.verts().filter(|(_, q)| q.x == 1.).map(|x| x.0).collect();
        m.translate(&ids, p(0., 0., 1.));
        solid(&m, 10.0); // the box plus a gable prism of 2*1/2 * 2
        assert_eq!(count(&m).2, 7);
    }

    #[test]
    fn moving_corner_folds_faces() {
        let mut m = cube();
        let id = m.verts().find(|(_, q)| *q == p(2., 2., 2.)).unwrap().0;
        m.translate(&HashSet::from([id]), p(0.3, 0.2, 1.));
        assert_eq!(count(&m).2, 9);
        assert!(m.volume().unwrap() > 8.0);
    }

    #[test]
    fn moving_whole_model_keeps_topology() {
        let mut m = cube();
        let ids: HashSet<u32> = m.verts().map(|x| x.0).collect();
        m.translate(&ids, p(3., -1., 5.));
        assert_eq!(count(&m), (8, 12, 6));
        solid(&m, 8.0);
    }

    #[test]
    fn welding_collapses_edge() {
        let mut m = cube();
        let id = m.verts().find(|(_, q)| *q == p(2., 2., 2.)).unwrap().0;
        m.translate(&HashSet::from([id]), p(0., 0., -2.));
        assert_eq!(m.verts().count(), 7);
        assert!(m.volume().is_some());
    }

    #[test]
    fn detach_and_append_round_trip() {
        let mut m = cube();
        let t = look(&m, TOP, p(1., 1., 0.));
        let lid = m.detach(&HashSet::from([t]), &HashSet::new());
        assert_eq!(count(&lid), (4, 4, 1));
        assert_eq!(count(&m), (8, 12, 5)); // edges shared with the walls stay
        m.append(&lid, &DAffine3::IDENTITY);
        solid(&m, 8.0);
        // Everything detached leaves nothing behind.
        let all: HashSet<u32> = m.faces().map(|x| x.0).collect();
        let whole = m.detach(&all, &HashSet::new());
        assert!(m.is_empty() && m.bounds().is_none());
        solid(&whole, 8.0);
        m.append(&whole, &DAffine3::from_translation(p(1., 0., 0.)));
        m.append(&whole, &DAffine3::from_translation(p(9., 0., 0.)));
        solid(&m, 16.0);
    }

    #[test]
    fn append_joins_touching_boxes() {
        let mut m = cube();
        m.append(&cube(), &DAffine3::from_translation(p(2., 0., 0.)));
        assert_eq!(count(&m), (12, 20, 11)); // one shared wall
        // Same place twice changes nothing.
        let before = count(&m);
        m.append(&cube(), &DAffine3::IDENTITY);
        assert_eq!(count(&m), before);
    }

    #[test]
    fn mirroring_a_hole_alone_keeps_it_a_hole() {
        let mut m = cube();
        rect(&mut m, 0.5, 0.5, 1.5, 1., 2.);
        let window = look(&m, p(1., 0.7, 9.), p(1., 0.7, 2.));
        m.push_pull(window, -1.);
        solid(&m, 7.5);
        let hole: HashSet<u32> = m.verts().filter(|(_, v)| v.x > 0.1 && v.x < 1.9).map(|v| v.0).collect();
        m.transform(&hole, &DAffine3::from_cols_array(&[-1., 0., 0., 0., 1., 0., 0., 0., 1., 2., 0., 0.]));
        let top = look(&m, p(0.2, 0.2, 9.), p(0.2, 0.2, 2.));
        assert!((m.area(m.face(top).unwrap()) - 3.5).abs() < 1e-9, "{}", m.area(m.face(top).unwrap()));
        m.push_pull(top, 1.);
        solid(&m, 11.);
    }

    #[test]
    fn mirroring_keeps_normals_outward() {
        let mut m = cube();
        // A hole, so that inner contours are covered too.
        rect(&mut m, 0.5, 0.5, 1.5, 1.5, 2.);
        let t = look(&m, TOP, p(1., 1., 0.));
        m.push_pull(t, -1.0).unwrap();
        solid(&m, 7.0);
        let all: HashSet<u32> = m.verts().map(|x| x.0).collect();
        let xf = DAffine3::from_rotation_x(0.4) * DAffine3::from_scale(p(-1.5, 2., 0.5));
        m.transform(&all, &xf);
        solid(&m, 10.5);
        // Still a working model: pull the pocket's floor back up.
        let top = xf.transform_vector3(DVec3::Z).normalize();
        let c = xf.transform_point3(p(1.03, 0.98, 1.));
        let floor = look(&m, c + top * 9., c);
        m.push_pull(floor, 0.25).unwrap();
        solid(&m, 11.25);
    }

    #[test]
    fn shrinking_welds_what_collapses() {
        let mut m = cube();
        m.draw(&[(p(0.001, 0., 2.), p(0.001, 2., 2.))], false);
        let all: HashSet<u32> = m.verts().map(|x| x.0).collect();
        m.transform(&all, &DAffine3::from_scale(DVec3::splat(1e-3)));
        assert_eq!(count(&m), (8, 12, 6));
        m.transform(&all, &DAffine3::from_scale(DVec3::splat(1e3)));
        solid(&m, 8.0);
    }

    #[test]
    fn json_round_trip_and_rejects_garbage() {
        let m = cube();
        let m2 = Model::from_json(&serde_json::to_string(&m).unwrap()).unwrap();
        solid(&m2, 8.0);
        assert!(Model::from_json("{").is_err());
        let bad = r#"{"verts":[[0,0,0]],"edges":[{"a":0,"b":7}],"faces":[]}"#;
        assert!(Model::from_json(bad).is_err());
    }
}
