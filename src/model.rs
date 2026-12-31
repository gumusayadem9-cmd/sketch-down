//! The modelling kernel: welded vertices, edges, and planar faces with holes.
//!
//! Every topological operation is built on `replan`: collect all edges lying in
//! one plane, trace the regions they enclose, and decide per region whether it
//! is a face. Drawing, splitting, erasing and push/pull all reduce to that.

use crate::frame::mirrored;
use crate::geom::*;
use glam::{DAffine3, DMat3, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod entity;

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
    /// Segments with the same number are one curve; 0 for edges that are on their own.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group: u32,
    /// 0 while visible, else when it was hidden: later ones have higher numbers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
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
    pub color: Option<[u8; 3]>,
    /// Like `Edge::hidden`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Model {
    verts: Vec<Option<DVec3>>,
    edges: Vec<Option<Edge>>,
    faces: Vec<Option<Face>>,
    #[serde(skip)]
    lookup: HashMap<(u32, u32), u32>,
    /// Curve that edges added with `curve` set belong to, see `with_pen`.
    #[serde(skip)]
    pen: u32,
}

/// Polygon toggled into a plane by `replan`.
struct Patch {
    loops: Vec<Vec<DVec3>>,
    n: DVec3,
    color: Option<[u8; 3]>,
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
        self.edges.get(i as usize)?.as_ref()
    }
    pub fn face(&self, i: u32) -> Option<&Face> {
        self.faces.get(i as usize)?.as_ref()
    }
    pub fn verts(&self) -> impl Iterator<Item = (u32, DVec3)> + '_ {
        self.verts.iter().enumerate().filter_map(|(i, v)| Some((i as u32, (*v)?)))
    }
    pub fn edges(&self) -> impl Iterator<Item = (u32, &Edge)> {
        self.edges.iter().enumerate().filter_map(|(i, e)| Some((i as u32, e.as_ref()?)))
    }
    pub fn faces(&self) -> impl Iterator<Item = (u32, &Face)> {
        self.faces.iter().enumerate().filter_map(|(i, f)| Some((i as u32, f.as_ref()?)))
    }
    pub fn is_empty(&self) -> bool {
        self.edges().next().is_none()
    }
    /// Rough heap size, used to bound the undo history.
    pub fn bytes(&self) -> usize {
        self.verts.len() * 32 + self.edges.len() * 48 + self.faces.len() * 160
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
        let l2 = self.loops2(f, &Basis::new(DVec3::ZERO, f.n));
        let ids: Vec<u32> = f.loops.iter().flatten().copied().collect();
        triangulate(&l2).into_iter().map(|t| t.map(|i| ids[i])).collect()
    }
    pub fn area(&self, f: &Face) -> f64 {
        f.loops.iter().map(|l| newell(&l.iter().map(|&v| self.v(v)).collect::<Vec<_>>()).dot(f.n) * 0.5).sum()
    }
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        self.verts().fold(None, |b, (_, p)| {
            Some(b.map_or((p, p), |(l, h): (DVec3, DVec3)| (l.min(p), h.max(p))))
        })
    }
    fn face_edges<'a>(&'a self, f: &'a Face) -> impl Iterator<Item = u32> + 'a {
        f.loops.iter().flat_map(move |l| {
            (0..l.len()).filter_map(move |i| self.lookup.get(&key(l[i], l[(i + 1) % l.len()])).copied())
        })
    }
    pub fn edges_of_face(&self, id: u32) -> Vec<u32> {
        self.face(id).map(|f| self.face_edges(f).collect()).unwrap_or_default()
    }
    /// Faces using each edge.
    pub fn edge_faces(&self) -> HashMap<u32, Vec<u32>> {
        let mut m: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, f) in self.faces() {
            for e in self.face_edges(f) {
                m.entry(e).or_default().push(i);
            }
        }
        m
    }
    /// Volume when every edge is shared by exactly two faces.
    pub fn volume(&self) -> Option<f64> {
        let ef = self.edge_faces();
        if self.is_empty() || self.edges().any(|(i, _)| ef.get(&i).is_none_or(|f| f.len() != 2)) {
            return None;
        }
        let mut six = 0.0;
        for (_, f) in self.faces() {
            six += self.triangles(f).iter().map(|t| self.v(t[0]).dot(self.v(t[1]).cross(self.v(t[2])))).sum::<f64>();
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
        let ok = |v: &u32| matches!(m.verts.get(*v as usize), Some(Some(p)) if p.is_finite());
        for e in m.edges.iter().flatten() {
            if !ok(&e.a) || !ok(&e.b) || e.a == e.b {
                return Err("invalid edge".into());
            }
        }
        for f in m.faces.iter().flatten() {
            let bad_loop = |l: &Vec<u32>| l.len() < 3 || !l.iter().all(ok);
            if f.loops.is_empty() || f.loops.iter().any(bad_loop) || !((f.n.length() - 1.0).abs() < 1e-6) {
                return Err("invalid face".into());
            }
        }
        m.reindex();
        m.renumber_curves(1);
        for f in m.faces.iter().flatten() {
            if m.face_edges(f).count() != f.loops.iter().map(Vec::len).sum::<usize>() {
                return Err("face without edges".into());
            }
        }
        Ok(m)
    }
    fn reindex(&mut self) {
        self.lookup = self.edges().map(|(i, e)| (key(e.a, e.b), i)).collect();
    }

    // ---- primitive edits --------------------------------------------------

    fn vertex_at(&self, p: DVec3) -> Option<u32> {
        self.verts().find(|(_, q)| q.distance_squared(p) < EPS * EPS).map(|x| x.0)
    }
    fn push_vertex(&mut self, p: DVec3) -> u32 {
        self.verts.push(Some(p));
        self.verts.len() as u32 - 1
    }
    /// Welds to an existing vertex, or splits the edge the point lies on.
    fn add_vertex(&mut self, p: DVec3) -> u32 {
        if let Some(v) = self.vertex_at(p) {
            return v;
        }
        let on = self.edges().find_map(|(i, e)| {
            let (a, d) = (self.v(e.a), self.v(e.b) - self.v(e.a));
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
        let i = self.edges.len() as u32;
        self.edges.push(Some(Edge { a, b, soft, curve, group: if curve { self.pen } else { 0 }, hidden: 0 }));
        self.lookup.insert(key(a, b), i);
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
        if let Some(e) = self.edges[i as usize].take() {
            self.lookup.remove(&key(e.a, e.b));
        }
    }
    fn split_edge(&mut self, i: u32, v: u32) {
        let Some(e) = self.edges[i as usize] else { return };
        self.drop_edge(i);
        self.add_edge_like(e.a, v, e);
        self.add_edge_like(v, e.b, e);
        let k = key(e.a, e.b);
        for l in self.faces.iter_mut().flatten().flat_map(|f| &mut f.loops) {
            let mut j = 0;
            while j < l.len() {
                if key(l[j], l[(j + 1) % l.len()]) == k {
                    l.insert(j + 1, v);
                    j += 1;
                }
                j += 1;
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
        for (i, p) in self.verts() {
            if i == va || i == vb || p.cmplt(lo).any() || p.cmpgt(hi).any() {
                continue;
            }
            let t = (p - a).dot(d) / (len * len);
            if t > 0.0 && t < 1.0 && (a + d * t).distance(p) < EPS {
                cuts.push((t, i));
            }
        }
        let mut cross = vec![];
        for (i, e) in self.edges() {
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
        let basis = plane.basis();
        let on: Vec<bool> = self.verts.iter().map(|v| v.is_some_and(|p| plane.contains(p))).collect();
        let segs: Vec<(u32, u32)> =
            self.edges().filter(|(_, e)| on[e.a as usize] && on[e.b as usize]).map(|(_, e)| (e.a, e.b)).collect();
        let old: Vec<u32> = self
            .faces()
            .filter(|(_, f)| f.loops[0].iter().all(|&v| on[v as usize]))
            .map(|(i, _)| i)
            .collect();
        if segs.len() < 3 && old.is_empty() {
            return;
        }
        let pos = |v: u32| basis.to2(self.v(v));
        let regions = trace(&segs, pos);

        struct Old {
            id: u32,
            loops: Vec<Vec<DVec2>>,
            key: Vec<u32>,
        }
        let loop_key = |l: &[Vec<u32>]| {
            let mut k: Vec<u32> = l.iter().flatten().copied().collect();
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

        let mut keep = HashSet::new();
        let mut made = vec![];
        for loops in regions {
            let l2: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| pos(v)).collect()).collect();
            let Some(p) = interior_point(&l2) else { continue };
            let was = olds.iter().find(|o| inside(p, o.loops.iter().map(|l| &l[..])));
            let patch = patches.iter().zip(&patches2).find(|(_, l)| inside(p, l.iter().map(|l| &l[..])));
            let (mut n, color, hidden) = match (was, patch) {
                (Some(_), Some((p, _))) if !p.union => continue,
                (Some(o), _) => {
                    if !keep.contains(&o.id) && o.key == loop_key(&loops) {
                        keep.insert(o.id);
                        continue;
                    }
                    let f = self.face(o.id).unwrap();
                    (f.n, f.color, f.hidden)
                }
                (None, Some((p, _))) => (p.n, p.color, 0),
                (None, None) => {
                    let l = &loops[0];
                    let touches = (0..l.len()).any(|i| fresh.contains(&self.lookup[&key(l[i], l[(i + 1) % l.len()])]));
                    if !touches {
                        continue;
                    }
                    // Fresh faces look up when they can.
                    let up = if plane.n.z.abs() > 1e-6 { plane.n.z } else { -plane.n.y - plane.n.x * 1e-3 };
                    (if up < 0.0 { -plane.n } else { plane.n }, None, 0)
                }
            };
            let mut loops = loops;
            if n.dot(plane.n) < 0.0 {
                loops.iter_mut().for_each(|l| l.reverse());
                n = -plane.n;
            } else {
                n = plane.n;
            }
            made.push(Face { loops, n, color, hidden });
        }
        for o in old {
            if !keep.contains(&o) {
                self.faces[o as usize] = None;
            }
        }
        self.faces.extend(made.into_iter().map(Some));
    }

    fn sweep_orphans(&mut self) {
        let mut used = vec![false; self.verts.len()];
        for (_, e) in self.edges() {
            used[e.a as usize] = true;
            used[e.b as usize] = true;
        }
        for (v, u) in self.verts.iter_mut().zip(used) {
            if !u {
                *v = None;
            }
        }
        while matches!(self.verts.last(), Some(None)) {
            self.verts.pop();
        }
        while matches!(self.edges.last(), Some(None)) {
            self.edges.pop();
        }
        while matches!(self.faces.last(), Some(None)) {
            self.faces.pop();
        }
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
            out.faces.push(Some(Face { loops, ..f.clone() }));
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
                self.faces.push(Some(Face { loops, ..f.clone() }));
            }
            self.sweep_orphans();
            return;
        }
        let used = other.edge_faces();
        let mut loose = vec![];
        for (i, e) in other.edges() {
            let (a, b) = (other.v(e.a), other.v(e.b));
            if used.contains_key(&i) {
                let n = self.edges.len() as u32;
                let along = self.with_pen(e.group, |m| m.insert_segment(a, b, e.soft, e.curve));
                self.hide_edges(along.into_iter().filter(|i| *i >= n), e.hidden);
            } else {
                loose.push((a, b, *e));
            }
        }
        for (_, f) in other.faces() {
            let loops = other.loops3(f);
            let pl = Plane::new(loops[0][0], f.n);
            let within = interior_point(&other.loops2(f, &pl.basis())).filter(|_| f.hidden > 0);
            let n = self.faces.len();
            self.replan(&pl, &HashSet::new(), &[Patch { loops, n: f.n, color: f.color, union: true }]);
            if let Some(p) = within {
                let b = pl.basis();
                let of = |g: &Face| pl.contains(self.v(g.loops[0][0])) && inside(p, self.loops2(g, &b).iter().map(|l| &l[..]));
                let made = (n..self.faces.len()).find(|&i| self.faces[i].as_ref().is_some_and(of));
                made.and_then(|i| self.faces[i].as_mut()).into_iter().for_each(|g| g.hidden = f.hidden);
            }
        }
        for (a, b, e) in loose {
            let n = self.edges.len() as u32;
            self.with_pen(e.group, |m| m.draw(&[(a, b)], e.curve));
            let along = self.edges().filter(|(i, x)| *i >= n && on_segment((self.v(x.a) + self.v(x.b)) * 0.5, a, b));
            let along: Vec<u32> = along.map(|x| x.0).collect();
            self.hide_edges(along, e.hidden);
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
        let mut placed = vec![];
        for &(a, b) in segs {
            placed.extend(self.insert_segment(a, b, false, curve));
        }
        // Later segments may have split earlier ones: resolve again by position.
        let mut fresh = HashSet::new();
        for (i, e) in self.edges() {
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            if segs.iter().any(|&(a, b)| on_segment(m, a, b)) {
                fresh.insert(i);
            }
        }
        if placed.is_empty() {
            return;
        }
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for &i in &fresh {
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
        for &i in &fresh {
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

    /// Removes edges. Coplanar neighbours merge, other adjacent faces disappear.
    pub fn erase_edges(&mut self, ids: &HashSet<u32>) {
        let ef = self.edge_faces();
        let mut dead = HashSet::new();
        let mut planes: Vec<Plane> = vec![];
        for e in ids {
            let fs = ef.get(e).map(|f| &f[..]).unwrap_or(&[]);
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
            if (e as usize) < self.edges.len() {
                self.drop_edge(e);
            }
        }
        for p in planes {
            self.replan(&p, &HashSet::new(), &[]);
        }
        self.sweep_orphans();
    }

    pub fn erase_faces(&mut self, ids: impl IntoIterator<Item = u32>) {
        for i in ids {
            if let Some(f) = self.faces.get_mut(i as usize) {
                *f = None;
            }
        }
        self.sweep_orphans();
    }

    pub fn paint(&mut self, id: u32, color: Option<[u8; 3]>) {
        if let Some(Some(f)) = self.faces.get_mut(id as usize) {
            f.color = color;
        }
    }

    pub fn reverse(&mut self, id: u32) {
        if let Some(Some(f)) = self.faces.get_mut(id as usize) {
            f.n = -f.n;
            f.loops.iter_mut().for_each(|l| l.reverse());
        }
    }

    /// Number of faces crossed by a ray leaving `p`, ignoring the one it starts on.
    fn crossings(&self, p: DVec3, d: DVec3) -> usize {
        self.faces().filter(|(_, f)| self.hit(f, &Ray { o: p, d }).is_some_and(|t| t > EPS)).count()
    }

    /// Extrudes a face along its normal. Carving, cutting through and extending
    /// existing walls all follow from toggling the swept walls into their planes.
    pub fn push_pull(&mut self, id: u32, dist: f64) -> Option<u32> {
        let f = self.face(id)?.clone();
        let base = self.plane(&f);
        let bb = base.basis();
        let inner = interior_point(&self.loops2(&f, &bb))?;
        let p = bb.o + bb.u * inner.x + bb.v * inner.y;

        // Which side is solid decides whether the base is a wall or a sheet.
        let behind = self.crossings(p, -f.n) % 2 == 1;
        let front = self.crossings(p, f.n) % 2 == 1;
        let attached = behind || front;
        let mut out = f.n; // outward normal of the solid
        let mut loops = self.loops3(&f);
        let mut d = dist;
        if front && !behind {
            out = -out;
            d = -d;
            loops.iter_mut().for_each(|l| l.reverse());
        }
        // Carving stops at the first parallel wall, which cuts a clean hole.
        if attached && d < 0.0 {
            for (i, g) in self.faces() {
                if i != id
                    && g.n.dot(out).abs() > 1.0 - 1e-10
                    && let Some(t) = self.hit(g, &Ray { o: p, d: -out })
                    && t > EPS
                {
                    d = d.max(-t);
                }
            }
        }
        if d.abs() < EPS {
            return None;
        }
        let shift = out * d;
        let cap_n = if attached { out } else { out * d.signum() };
        if attached {
            self.faces[id as usize] = None;
        } else {
            let g = self.faces[id as usize].as_mut().unwrap();
            if g.n.dot(cap_n) > 0.0 {
                g.n = -g.n;
                g.loops.iter_mut().for_each(|l| l.reverse());
            }
        }

        // Swept skeleton.
        let fresh = self.next_group();
        let mut moved: HashMap<u32, u32> = HashMap::new();
        let mut touched = vec![];
        let mut quads = vec![];
        for (l, ids) in loops.iter().zip(&f.loops) {
            let n = l.len();
            let mut ids = ids.clone();
            if front && !behind {
                ids.reverse();
            }
            let curved: Vec<Option<u32>> = (0..n)
                .map(|i| {
                    let e = self.lookup.get(&key(ids[i], ids[(i + 1) % n]));
                    e.and_then(|&e| self.edge(e)).filter(|e| e.curve).map(|e| e.group)
                })
                .collect();
            for i in 0..n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                let side = (b - a).cross(out).normalize();
                let soft = curved[i].is_some() && curved[i] == curved[(i + n - 1) % n];
                touched.push((a, b));
                quads.push(Patch {
                    loops: vec![vec![a, b, b + shift, a + shift]],
                    n: if attached && d < 0.0 { -side } else { side },
                    color: f.color,
                    union: false,
                });
                self.insert_segment(a, a + shift, soft, false);
                let next = fresh + moved.len() as u32;
                let pen = curved[i].map_or(0, |g| *moved.entry(g).or_insert(next));
                self.with_pen(pen, |m| m.insert_segment(a + shift, b + shift, false, curved[i].is_some()));
                touched.push((a, a + shift));
                touched.push((a + shift, b + shift));
            }
        }
        let none = HashSet::new();
        for q in quads {
            let pl = Plane::new(q.loops[0][0], q.n);
            self.replan(&pl, &none, &[q]);
        }
        let cap = Patch {
            loops: loops.iter().map(|l| l.iter().map(|&q| q + shift).collect()).collect(),
            n: cap_n,
            color: f.color,
            union: false,
        };
        self.replan(&Plane::new(loops[0][0] + shift, cap_n), &none, &[cap]);

        // Tidy: drop edges that no longer separate anything.
        let ef = self.edge_faces();
        let mut gone = HashSet::new();
        let mut ends = HashSet::new();
        for (i, e) in self.edges() {
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            if !touched.iter().any(|&(a, b)| on_segment(m, a, b)) {
                continue;
            }
            ends.extend([e.a, e.b]);
            let redundant = match ef.get(&i).map(|f| &f[..]).unwrap_or(&[]) {
                [] => true,
                &[x, y] if x != y => {
                    let (x, y) = (self.face(x).unwrap(), self.face(y).unwrap());
                    let p = self.plane(x);
                    x.color == y.color && y.loops[0].iter().all(|&v| p.contains(self.v(v)))
                }
                _ => false,
            };
            if redundant {
                gone.insert(i);
            }
        }
        self.erase_edges(&gone);
        for v in ends {
            self.dissolve(v);
        }
        self.sweep_orphans();
        let q = p + shift;
        self.faces()
            .find(|(_, g)| {
                let pl = self.plane(g);
                let b = pl.basis();
                pl.contains(q)
                    && g.n.dot(out).abs() > 1.0 - 1e-9
                    && inside(b.to2(q), self.loops2(g, &b).iter().map(|l| &l[..]))
            })
            .map(|x| x.0)
    }

    /// Removes a vertex that merely subdivides a straight edge.
    fn dissolve(&mut self, v: u32) {
        if !matches!(self.verts.get(v as usize), Some(Some(_))) {
            return;
        }
        let at: Vec<(u32, Edge)> = self.edges().filter(|(_, e)| e.a == v || e.b == v).map(|(i, e)| (i, *e)).collect();
        let [(i, x), (j, y)] = at[..] else { return };
        let (a, b) = (x.a ^ x.b ^ v, y.a ^ y.b ^ v);
        let (p, q, m) = (self.v(a), self.v(b), self.v(v));
        let straight = (p - m).normalize().dot((q - m).normalize()) < -1.0 + 1e-10;
        let alike = (x.soft, x.curve, x.group, x.hidden) == (y.soft, y.curve, y.group, y.hidden);
        if !straight || !alike || self.lookup.contains_key(&key(a, b)) {
            return;
        }
        self.drop_edge(i);
        self.drop_edge(j);
        self.add_edge_like(a, b, x);
        for l in self.faces.iter_mut().flatten().flat_map(|f| &mut f.loops) {
            l.retain(|&w| w != v);
        }
        self.verts[v as usize] = None;
    }

    /// Scaling down can bring moved vertices together; adds those to `remap`.
    fn weld_shrunk(&self, ids: &HashSet<u32>, remap: &mut HashMap<u32, u32>) {
        let mut at: Vec<(DVec3, u32)> = self.verts().filter(|v| ids.contains(&v.0)).map(|(i, p)| (p, i)).collect();
        at.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.1.cmp(&b.1)));
        for (k, &(p, i)) in at.iter().enumerate() {
            if remap.contains_key(&i) {
                continue;
            }
            for &(q, j) in at[k + 1..].iter().take_while(|x| x.0.x - p.x < EPS) {
                if q.distance_squared(p) < EPS * EPS {
                    remap.entry(j).or_insert(i);
                }
            }
        }
    }
    pub fn translate(&mut self, ids: &HashSet<u32>, delta: DVec3) {
        self.transform(ids, &DAffine3::from_translation(delta));
    }
    /// Moves vertices, welding them where they land and folding faces that stop being flat.
    pub fn transform(&mut self, ids: &HashSet<u32>, xf: &DAffine3) {
        for &i in ids {
            if let Some(Some(p)) = self.verts.get_mut(i as usize) {
                *p = xf.transform_point3(*p);
            }
        }
        if mirrored(xf) {
            // Contours run around the outward normal; mirroring turns them the other way.
            for f in self.faces.iter_mut().flatten().filter(|f| f.loops.iter().flatten().all(|v| ids.contains(v))) {
                f.loops.iter_mut().for_each(|l| l.reverse());
            }
        }
        // Weld.
        let still: Vec<(u32, DVec3)> = self.verts().filter(|(i, _)| !ids.contains(i)).collect();
        let mut remap: HashMap<u32, u32> = HashMap::new();
        for &i in ids {
            let Some(Some(p)) = self.verts.get(i as usize).copied() else { continue };
            if let Some((j, _)) = still.iter().find(|(_, q)| q.distance_squared(p) < EPS * EPS) {
                remap.insert(i, *j);
            }
        }
        if !xf.matrix3.abs_diff_eq(DMat3::IDENTITY, 0.0) {
            self.weld_shrunk(ids, &mut remap);
        }
        if !remap.is_empty() {
            let r = |v: u32| remap.get(&v).copied().unwrap_or(v);
            let old = std::mem::take(&mut self.edges);
            self.lookup.clear();
            for e in old.into_iter().flatten() {
                let (a, b) = (r(e.a), r(e.b));
                if a != b {
                    self.add_edge_like(a, b, e);
                }
            }
            for slot in &mut self.faces {
                let Some(f) = slot else { continue };
                for l in &mut f.loops {
                    l.iter_mut().for_each(|v| *v = r(*v));
                    l.dedup();
                    while l.len() > 1 && l[0] == l[l.len() - 1] {
                        l.pop();
                    }
                }
                if f.loops[0].len() < 3 {
                    *slot = None;
                } else {
                    f.loops.retain(|l| l.len() > 2);
                }
            }
        }
        // Refresh normals; fold what is no longer planar.
        for i in 0..self.faces.len() {
            let Some(f) = self.faces[i].clone() else { continue };
            if !f.loops.iter().flatten().any(|v| ids.contains(v) || remap.values().any(|w| w == v)) {
                continue;
            }
            let pts = self.loops3(&f);
            let n = newell(&pts[0]);
            if n.length() < 1e-10 {
                self.faces[i] = None;
                continue;
            }
            let n = n.normalize();
            let pl = Plane::new(pts[0][0], n);
            if pts.iter().flatten().all(|&p| pl.contains(p)) {
                self.faces[i].as_mut().unwrap().n = n;
                continue;
            }
            self.faces[i] = None;
            for t in self.triangles(&Face { n, ..f.clone() }) {
                let q = t.map(|v| self.v(v));
                let m = newell(&q);
                if m.length() < 1e-10 {
                    continue;
                }
                for k in 0..3 {
                    self.add_edge(t[k], t[(k + 1) % 3], false, false);
                }
                self.faces.push(Some(Face { loops: vec![t.to_vec()], n: m.normalize(), color: f.color, hidden: f.hidden }));
            }
        }
        self.sweep_orphans();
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
    let ix = |v: u32| ids.binary_search(&v).unwrap();
    let pts: Vec<DVec2> = ids.iter().map(|&v| pos(v)).collect();
    let mut adj: Vec<Vec<usize>> = vec![vec![]; ids.len()];
    for &(a, b) in segs {
        let (a, b) = (ix(a), ix(b));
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
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let (mut solid, mut voids) = (vec![], vec![]);
    for a in 0..ids.len() {
        for &b in &adj[a] {
            if seen.contains(&(a, b)) {
                continue;
            }
            let (mut u, mut v, mut cyc) = (a, b, vec![]);
            while seen.insert((u, v)) {
                cyc.push(u);
                let l = &adj[v];
                let k = l.iter().position(|&w| w == u).unwrap();
                (u, v) = (v, l[(k + l.len() - 1) % l.len()]);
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
    for (c, cyc) in voids {
        let p = pts[cyc[0]];
        let host = solid
            .iter_mut()
            .filter(|s| s.1 != c && inside(p, [&s.2[..]]))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(h) = host {
            h.3.push(cyc);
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

    fn p(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }
    fn ring(m: &mut Model, pts: &[DVec3], curve: bool) {
        let s: Vec<_> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
        m.draw(&s, curve);
    }
    fn rect(m: &mut Model, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) {
        ring(m, &[p(x0, y0, z), p(x1, y0, z), p(x1, y1, z), p(x0, y1, z)], false);
    }
    /// Face hit when looking from `from` towards `to`.
    fn look(m: &Model, from: DVec3, to: DVec3) -> u32 {
        m.raycast(&Ray { o: from, d: (to - from).normalize() }).expect("a face").1
    }
    fn count(m: &Model) -> (usize, usize, usize) {
        (m.verts().count(), m.edges().count(), m.faces().count())
    }
    /// Closed, and every edge is walked once in each direction (consistent, outward normals).
    fn solid(m: &Model, vol: f64) {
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
    fn cube() -> Model {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0).unwrap();
        m
    }
    const TOP: DVec3 = DVec3::new(1.03, 0.98, 9.0);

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
