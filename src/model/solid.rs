//! Solids: telling whether a model encloses a volume, and combining two that do.
//!
//! Both surfaces are cut along the lines where they meet, which leaves regions that lie
//! wholly inside, outside or on the other solid. An operation is a choice of regions.

use super::cross::{Graph, Sheet, boxes, meet, overlaps};
use super::*;

/// Why a model is not a solid.
#[derive(Clone, Debug, PartialEq)]
pub enum Flaw {
    Empty,
    /// Edges beside fewer than two faces: gaps and stray lines.
    Open(Vec<u32>),
    /// Edges beside more than two faces.
    Crowded(Vec<u32>),
    /// Inside and outside cannot be told apart.
    Twisted,
    /// Faces that run through each other.
    Crossing(Vec<u32>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    /// What the first has beyond the second.
    Subtract,
    Intersect,
}

/// Where a region lies with respect to the other solid.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Out,
    In,
    /// On its surface, facing the same way.
    Same,
    /// On its surface, facing the other way.
    Opposite,
}

/// Winding number of a closed triangulated surface around a point: 1 inside, 0 outside.
fn winding(p: DVec3, tris: &[[DVec3; 3]]) -> f64 {
    let angle = |t: &[DVec3; 3]| {
        let [a, b, c] = t.map(|q| q - p);
        let (x, y, z) = (a.length(), b.length(), c.length());
        let den = x * y * z + a.dot(b) * z + b.dot(c) * x + c.dot(a) * y;
        a.dot(b.cross(c)).atan2(den)
    };
    tris.iter().map(angle).sum::<f64>() / std::f64::consts::TAU
}
/// Whether the winding number says inside; nothing when it says neither.
fn within(p: DVec3, tris: &[[DVec3; 3]]) -> Option<bool> {
    let w = winding(p, tris);
    let r = w.round();
    ((w - r).abs() < 0.05).then_some(r != 0.0)
}

impl Model {
    fn tris3(&self, f: &Face) -> impl Iterator<Item = [DVec3; 3]> + '_ {
        self.triangles(f).into_iter().map(|t| t.map(|v| self.v(v)))
    }
    fn inner_point(&self, f: &Face) -> Option<DVec3> {
        let b = self.plane(f).basis();
        let p = interior_point(&self.loops2(f, &b))?;
        Some(b.o + b.u * p.x + b.v * p.y)
    }
    fn sheets(&self) -> (Vec<u32>, Vec<Sheet>) {
        self.faces().map(|(i, f)| (i, Sheet::new(self.loops3(f), f.n))).unzip()
    }
    /// Edges that do not have exactly two faces.
    pub fn leaks(&self) -> Option<Flaw> {
        let ef = self.edge_faces();
        if ef.is_empty() {
            return Some(Flaw::Empty);
        }
        let of = |i: u32| ef.get(&i).map_or(0, Vec::len);
        let open: Vec<u32> = self.edges().map(|e| e.0).filter(|&i| of(i) < 2).collect();
        let crowded: Vec<u32> = self.edges().map(|e| e.0).filter(|&i| of(i) > 2).collect();
        if !open.is_empty() {
            Some(Flaw::Open(open))
        } else if !crowded.is_empty() {
            Some(Flaw::Crowded(crowded))
        } else {
            None
        }
    }
    /// Where faces run through others instead of meeting them in an edge: both, and the line.
    fn crossings(&self, mut f: impl FnMut([u32; 2], DVec3, DVec3)) {
        let (ids, sheets) = self.sheets();
        let around = boxes(&sheets, 0.0);
        overlaps(&around, &around, |i, j| {
            if i < j {
                meet(&sheets[i], &sheets[j], EPS, &mut |p, q, through| {
                    if through {
                        f([ids[i], ids[j]], p, q);
                    }
                });
            }
        });
    }
    /// The lines along which faces run through each other.
    pub fn crossing_lines(&self) -> Vec<(DVec3, DVec3)> {
        let mut lines = vec![];
        self.crossings(|_, p, q| lines.push((p, q)));
        lines
    }
    fn crossing(&self) -> Vec<u32> {
        let mut bad = HashSet::new();
        self.crossings(|faces, _, _| bad.extend(faces));
        let mut bad: Vec<u32> = bad.into_iter().collect();
        bad.sort_unstable();
        bad
    }
    /// What keeps the model from being a solid. Which way its faces look does not matter.
    pub fn flaw(&self) -> Option<Flaw> {
        self.leaks().or_else(|| self.outward().err())
    }
    /// The solid with all faces looking out of its material.
    pub fn outward(&self) -> Result<Model, Flaw> {
        if let Some(f) = self.leaks() {
            return Err(f);
        }
        let crossing = self.crossing();
        if !crossing.is_empty() {
            return Err(Flaw::Crossing(crossing));
        }
        let mut m = self.clone();
        let shells = m.align_shells().ok_or(Flaw::Twisted)?;
        let tris: Vec<Vec<[DVec3; 3]>> = shells
            .iter()
            .map(|s| s.iter().flat_map(|&f| m.tris3(m.face(f).unwrap())).collect())
            .collect();
        let bounds: Vec<(DVec3, DVec3)> = tris
            .iter()
            .map(|t| t.iter().flatten().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, p| (b.0.min(*p), b.1.max(*p))))
            .collect();
        for (i, shell) in shells.iter().enumerate() {
            // A shell inside another is a void, one inside that an island.
            let mut depth = 0;
            for (j, t) in tris.iter().enumerate() {
                let (a, b) = (bounds[i], bounds[j]);
                if i == j || a.0.cmplt(b.0 - EPS).any() || a.1.cmpgt(b.1 + EPS).any() {
                    continue;
                }
                let mut points = shell.iter().filter_map(|&f| m.inner_point(m.face(f).unwrap()));
                depth += points.find_map(|p| within(p, t)).unwrap_or(false) as usize;
            }
            let o = bounds[i].0;
            let six: f64 = tris[i].iter().map(|t| (t[0] - o).dot((t[1] - o).cross(t[2] - o))).sum();
            if (six > 0.0) != (depth % 2 == 0) {
                shell.iter().for_each(|&f| m.reverse(f));
            }
        }
        Ok(m)
    }
    /// Turns the faces of each connected surface the same way; returns the surfaces, or
    /// nothing if one has no two sides. Every edge must have two faces.
    fn align_shells(&mut self) -> Option<Vec<Vec<u32>>> {
        let ef = self.edge_faces();
        let directed = |m: &Self, f: u32, a: u32, b: u32| {
            let l = &m.face(f).unwrap().loops;
            l.iter().any(|l| (0..l.len()).any(|i| l[i] == a && l[(i + 1) % l.len()] == b))
        };
        let mut seen: HashSet<u32> = HashSet::new();
        let mut shells = vec![];
        for f in self.faces().map(|f| f.0).collect::<Vec<_>>() {
            if !seen.insert(f) {
                continue;
            }
            let (mut shell, mut i) = (vec![f], 0);
            while let Some(&f) = shell.get(i) {
                i += 1;
                for e in self.edges_of_face(f) {
                    let &Edge { a, b, .. } = self.edge(e).unwrap();
                    let g = *ef[&e].iter().find(|&&g| g != f)?;
                    let agree = directed(self, f, a, b) != directed(self, g, a, b);
                    if seen.insert(g) {
                        shell.push(g);
                        if !agree {
                            self.reverse(g);
                        }
                    } else if !agree {
                        return None;
                    }
                }
            }
            shells.push(shell);
        }
        Some(shells)
    }

    /// Without the voids inside a solid whose faces look outward.
    pub fn without_voids(&self) -> Model {
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for fs in self.edge_faces().into_values() {
            for w in fs.windows(2) {
                next.entry(w[0]).or_default().push(w[1]);
                next.entry(w[1]).or_default().push(w[0]);
            }
        }
        let mut seen = HashSet::new();
        let mut shells: Vec<(Vec<u32>, Vec<[DVec3; 3]>)> = vec![];
        for (f, _) in self.faces() {
            let (mut shell, mut todo) = (vec![], vec![f]);
            while let Some(f) = todo.pop() {
                if seen.insert(f) {
                    shell.push(f);
                    todo.extend(next.get(&f).into_iter().flatten());
                }
            }
            let tris: Vec<_> = shell.iter().flat_map(|&f| self.tris3(self.face(f).unwrap())).collect();
            let six: f64 = tris.iter().map(|t| t[0].dot(t[1].cross(t[2]))).sum();
            if six > 0.0 {
                shells.push((shell, tris));
            }
        }
        let mut keep = HashSet::new();
        for (i, (shell, _)) in shells.iter().enumerate() {
            let p = shell.iter().find_map(|&f| self.inner_point(self.face(f).unwrap()));
            let buried = shells.iter().enumerate().any(|(j, s)| i != j && p.and_then(|p| within(p, &s.1)) == Some(true));
            if !buried {
                keep.extend(shell);
            }
        }
        self.extract(&keep, &HashSet::new())
    }
}

/// Part of a face between the cuts.
struct Region {
    solid: usize,
    face: u32,
    /// As in `Face`, with points of the graph.
    loops: Vec<Vec<u32>>,
    side: Side,
}

/// A face of the result, from one region or several joined.
struct Part<'a> {
    r: &'a Region,
    loops: Vec<Vec<u32>>,
    f: &'a Face,
    n: DVec3,
}

/// Two solids cut along each other.
pub struct Cut {
    solids: [Model; 2],
    graph: Graph,
    regions: Vec<Region>,
    /// For each piece of an edge, the edge of either solid it is part of.
    origin: HashMap<(u32, u32), [Option<u32>; 2]>,
}

/// The surfaces could not be told apart within the tolerance.
#[derive(Debug)]
pub struct Muddled;

/// Combines solids whose faces look outward, as `outward` leaves them. What comes out is
/// closed, or there is an error.
pub fn combine(a: &Model, b: &Model, ops: &[Op]) -> Result<Vec<Model>, Muddled> {
    let volume = |m: &Model| m.faces().flat_map(|(_, f)| m.tris3(f)).map(|t| t[0].dot(t[1].cross(t[2]))).sum::<f64>() / 6.0;
    let (va, vb) = (volume(a), volume(b));
    // Nearly touching surfaces may be too close for one tolerance and not for another.
    'tol: for k in [1.0, 0.1, 4.0, 0.01, 0.3, 2.0] {
        let Ok(cut) = Cut::new(a, b, EPS * k) else { continue };
        let mut all = vec![];
        for &op in ops {
            let Some(m) = cut.pick(op) else { continue 'tol };
            let v = volume(&m);
            let slack = 1e-6 * (va + vb) + EPS;
            let fits = match op {
                Op::Union => v >= va.max(vb) - slack && v <= va + vb + slack,
                Op::Subtract => v >= va - vb - slack && v <= va + slack && v >= -slack,
                Op::Intersect => v <= va.min(vb) + slack && v >= -slack,
            };
            if !fits {
                continue 'tol;
            }
            all.push(m);
        }
        return Ok(all);
    }
    Err(Muddled)
}

impl Cut {
    fn new(a: &Model, b: &Model, tol: f64) -> Result<Self, Muddled> {
        let solids = [a.clone(), b.clone()];
        let mut graph = Graph::new(tol);
        // Faces beside each segment, numbered through both solids, and where it comes from.
        let mut owners: Vec<(Vec<u32>, [Option<u32>; 2])> = vec![];
        let sheets = [a.sheets(), b.sheets()];
        let base = [0, sheets[0].0.len() as u32];
        let mut of_edge: [HashMap<u32, usize>; 2] = Default::default();
        for (s, m) in solids.iter().enumerate() {
            let number: HashMap<u32, u32> = sheets[s].0.iter().zip(base[s]..).map(|(f, n)| (*f, n)).collect();
            let ef = m.edge_faces();
            for (i, e) in m.edges() {
                let mut from = [None; 2];
                from[s] = Some(i);
                of_edge[s].insert(i, graph.segs.len());
                owners.push((ef[&i].iter().map(|f| number[f]).collect(), from));
                graph.add(m.v(e.a), m.v(e.b));
            }
        }
        let [x, y] = [&sheets[0].1, &sheets[1].1];
        overlaps(&boxes(x, tol), &boxes(y, tol), |i, j| {
            meet(&x[i], &y[j], tol, &mut |p, q, _| {
                owners.push((vec![i as u32, base[1] + j as u32], [None; 2]));
                graph.add(p, q);
            });
        });
        let chains = graph.split();

        // What the pieces belong to, pieces in the same place being one.
        let mut origin: HashMap<(u32, u32), [Option<u32>; 2]> = HashMap::new();
        let mut beside: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (c, (faces, from)) in chains.iter().zip(&owners) {
            for w in c.windows(2).filter(|w| w[0] != w[1]) {
                let k = key(w[0], w[1]);
                let o = origin.entry(k).or_default();
                *o = [o[0].or(from[0]), o[1].or(from[1])];
                let l = beside.entry(k).or_default();
                faces.iter().for_each(|f| if !l.contains(f) { l.push(*f) });
            }
        }
        let mut lines: Vec<Vec<(u32, u32)>> = (0..x.len() + y.len()).map(|_| vec![]).collect();
        for (k, fs) in &beside {
            fs.iter().for_each(|&f| lines[f as usize].push(*k));
        }

        let mut regions: Vec<Region> = vec![];
        let mut size: Vec<(f64, DVec3)> = vec![];
        for (s, m) in solids.iter().enumerate() {
            for (k, &id) in sheets[s].0.iter().enumerate() {
                let f = m.face(id).unwrap();
                // Pieces of the contour, running so that the face is on their left.
                let mut rim: HashSet<(u32, u32)> = HashSet::new();
                for l in &f.loops {
                    for i in 0..l.len() {
                        let (v, w) = (l[i], l[(i + 1) % l.len()]);
                        let e = m.lookup[&key(v, w)];
                        let c = &chains[of_edge[s][&e]];
                        let forward = m.edge(e).unwrap().a == v;
                        rim.extend(c.windows(2).map(|w| if forward { (w[0], w[1]) } else { (w[1], w[0]) }));
                    }
                }
                let own = &mut lines[base[s] as usize + k];
                own.sort_unstable();
                let b = m.plane(f).basis();
                let whole = m.loops2(f, &b);
                let pos = |v: u32| b.to2(graph.at(v));
                for loops in trace(own, pos) {
                    let sides = || loops.iter().flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])));
                    let flat: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| pos(v)).collect()).collect();
                    let Some(p) = interior_point(&flat) else { continue };
                    let inner = sides().any(|e| rim.contains(&e));
                    let outer = sides().any(|e| rim.contains(&(e.1, e.0)));
                    if !(inner || !outer && inside(p, whole.iter().map(|l| &l[..]))) {
                        continue;
                    }
                    let area: f64 = flat.iter().map(|l| area2(l)).sum();
                    size.push((area, b.o + b.u * p.x + b.v * p.y));
                    regions.push(Region { solid: s, face: id, loops, side: Side::Out });
                }
            }
        }

        // Regions both solids have are where their surfaces touch.
        let mut known = vec![false; regions.len()];
        let mut same: HashMap<Vec<(u32, u32)>, usize> = HashMap::new();
        for i in 0..regions.len() {
            let mut k: Vec<(u32, u32)> = regions[i].sides().map(|e| key(e.0, e.1)).collect();
            k.sort_unstable();
            if regions[i].solid == 0 {
                same.insert(k, i);
            } else if let Some(&j) = same.get(&k) {
                let n = |r: &Region| solids[r.solid].face(r.face).unwrap().n;
                let side = if n(&regions[i]).dot(n(&regions[j])) > 0.0 { Side::Same } else { Side::Opposite };
                for r in [i, j] {
                    regions[r].side = side;
                    known[r] = true;
                }
            }
        }

        // The others change sides only across a line that is on both surfaces.
        let mut next: HashMap<(usize, (u32, u32)), Vec<usize>> = HashMap::new();
        for (i, r) in regions.iter().enumerate() {
            for e in r.sides() {
                let k = key(e.0, e.1);
                let l = &beside[&k];
                if !(l.iter().any(|f| *f < base[1]) && l.iter().any(|f| *f >= base[1])) {
                    next.entry((r.solid, k)).or_default().push(i);
                }
            }
        }
        let tris = [0, 1].map(|s: usize| {
            let m = &solids[s];
            m.faces().flat_map(|(_, f)| m.tris3(f)).collect::<Vec<_>>()
        });
        for i in 0..regions.len() {
            if known[i] {
                continue;
            }
            known[i] = true;
            let (mut patch, mut k) = (vec![i], 0);
            while let Some(&j) = patch.get(k) {
                k += 1;
                for e in regions[j].sides().collect::<Vec<_>>() {
                    for &n in next.get(&(regions[j].solid, key(e.0, e.1))).into_iter().flatten() {
                        if !std::mem::replace(&mut known[n], true) {
                            patch.push(n);
                        }
                    }
                }
            }
            patch.sort_by(|&a, &b| size[b].0.total_cmp(&size[a].0));
            let other = &tris[1 - regions[i].solid];
            let inside = patch.iter().take(8).find_map(|&r| within(size[r].1, other)).ok_or(Muddled)?;
            patch.into_iter().for_each(|r| regions[r].side = if inside { Side::In } else { Side::Out });
        }
        Ok(Self { solids, graph, regions, origin })
    }

    /// Whether an operation takes a region, and whether it has to face the other way.
    fn takes(op: Op, r: &Region) -> Option<bool> {
        let first = r.solid == 0;
        match (op, r.side) {
            (Op::Union, Side::Out) | (Op::Intersect, Side::In) => Some(false),
            (Op::Union | Op::Intersect, Side::Same) if first => Some(false),
            (Op::Subtract, Side::Out | Side::Opposite) if first => Some(false),
            (Op::Subtract, Side::In) if !first => Some(true),
            _ => None,
        }
    }

    /// The result of an operation, or nothing if it is not closed.
    fn pick(&self, op: Op) -> Option<Model> {
        let parts: Vec<Part> = self
            .regions
            .iter()
            .filter_map(|r| {
                let turn = Self::takes(op, r)?;
                let f = self.solids[r.solid].face(r.face).unwrap();
                let mut loops = r.loops.clone();
                if turn {
                    loops.iter_mut().for_each(|l| l.reverse());
                }
                Some(Part { r, loops, f, n: if turn { -f.n } else { f.n } })
            })
            .collect();
        // Walked as often one way as the other, every edge closes.
        let mut uses: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::new();
        for (i, p) in parts.iter().enumerate() {
            for (a, b) in sides(&p.loops) {
                uses.entry(key(a, b)).or_default().push((i, a < b));
            }
        }
        if uses.values().any(|u| 2 * u.iter().filter(|x| x.1).count() != u.len()) {
            return None;
        }

        // Join what the cuts have needlessly divided.
        let mut root: Vec<usize> = (0..parts.len()).collect();
        fn find(root: &mut [usize], mut i: usize) -> usize {
            while root[i] != i {
                root[i] = root[root[i]];
                i = root[i];
            }
            i
        }
        let mut order: Vec<(u32, u32)> = uses.keys().copied().collect();
        order.sort_unstable();
        for k in &order {
            let [(i, _), (j, _)] = uses[k][..] else { continue };
            let (x, y) = (&parts[i], &parts[j]);
            let one = (x.r.solid, x.r.face) == (y.r.solid, y.r.face);
            let level = || {
                let pl = [x, y].map(|p| Plane::new(self.graph.at(p.loops[0][0]), p.n));
                let on = |pl: &Plane, p: &Part| p.loops.iter().flatten().all(|&v| pl.contains(self.graph.at(v)));
                x.n.dot(y.n) > 0.9 && on(&pl[0], y) && on(&pl[1], x)
            };
            let alike = Paint::joins(x.f.color, y.f.color, x.n) && x.f.hidden == y.f.hidden;
            if one || x.r.solid != y.r.solid && alike && level() {
                let (i, j) = (find(&mut root, i), find(&mut root, j));
                root[i.max(j)] = i.min(j);
            }
        }
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..parts.len() {
            let r = find(&mut root, i);
            groups.entry(r).or_default().push(i);
        }
        let mut roots: Vec<usize> = groups.keys().copied().collect();
        roots.sort_unstable();
        // The faces, each as one of the parts it was made of and its loops.
        let mut faces: Vec<(usize, Vec<Vec<u32>>)> = vec![];
        for r in roots {
            let g = &groups[&r];
            if let [i] = g[..] {
                faces.push((i, parts[i].loops.clone()));
                continue;
            }
            let all: HashSet<(u32, u32)> = g.iter().flat_map(|&i| sides(&parts[i].loops)).collect();
            let rim: HashSet<(u32, u32)> = all.iter().filter(|e| !all.contains(&(e.1, e.0))).copied().collect();
            let mut segs: Vec<(u32, u32)> = rim.iter().map(|e| key(e.0, e.1)).collect();
            segs.sort_unstable();
            let b = Basis::new(DVec3::ZERO, parts[r].n);
            let traced = trace(&segs, |v| b.to2(self.graph.at(v)));
            faces.extend(traced.into_iter().filter(|l| sides(l).any(|e| rim.contains(&e))).map(|l| (r, l)));
        }

        let face = |(i, loops): (usize, _)| Part { loops, ..parts[i] };
        self.build(faces.into_iter().map(face).collect())
    }

    fn build(&self, mut faces: Vec<Part>) -> Option<Model> {
        let first = self.solids[0].next_group();
        // Which solids have a face beside each edge.
        let mut beside: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for p in &faces {
            sides(&p.loops).for_each(|e| beside.entry(key(e.0, e.1)).or_default().push(p.r.solid));
        }
        let look = |k: &(u32, u32)| {
            let from = self.origin[k];
            let src = [0, 1].map(|s: usize| {
                let mut e = *from[s].and_then(|i| self.solids[s].edge(i))?;
                if s == 1 && e.group > 0 {
                    e.group += first;
                }
                Some(e)
            });
            let plain = Edge { a: k.0, b: k.1, soft: false, curve: false, group: 0, hidden: 0, tag: 0 };
            let curve = src.iter().flatten().find(|e| e.curve || e.group > 0);
            // Smooth or hidden only as far as the faces beside it are still the ones it joined.
            let mut whole = src.iter().enumerate().filter(|(s, e)| e.is_some() && beside[k].iter().all(|b| b == s));
            let own = whole.next().and_then(|x| *x.1);
            Edge {
                curve: curve.is_some_and(|e| e.curve),
                group: curve.map_or(0, |e| e.group),
                soft: own.is_some_and(|e| e.soft),
                hidden: own.map_or(0, |e| e.hidden),
                ..plain
            }
        };
        let mut edges: HashMap<(u32, u32), Edge> = beside.keys().map(|k| (*k, look(k))).collect();

        // Points that only divide a straight edge go, except where one of the solids had them.
        let mut ends: HashMap<u32, Vec<u32>> = HashMap::new();
        for &(a, b) in edges.keys() {
            ends.entry(a).or_default().push(b);
            ends.entry(b).or_default().push(a);
        }
        let mut order: Vec<u32> = ends.keys().copied().collect();
        order.sort_unstable();
        let mut gone: HashSet<u32> = HashSet::new();
        for v in order {
            let [p, q] = ends[&v][..] else { continue };
            let (k, l) = (key(p, v), key(q, v));
            let split = (0..2).any(|s| {
                let of = |k| self.origin.get(&k).and_then(|o| o[s]);
                matches!((of(k), of(l)), (Some(x), Some(y)) if x != y)
            });
            let (x, y) = (edges[&k], edges[&l]);
            let alike = (x.soft, x.curve, x.group, x.hidden) == (y.soft, y.curve, y.group, y.hidden);
            let [a, b, m] = [p, q, v].map(|v| self.graph.at(v));
            let straight = (a - m).normalize().dot((b - m).normalize()) < -1.0 + 1e-4;
            if split || !alike || !straight || edges.contains_key(&key(p, q)) {
                continue;
            }
            edges.remove(&k);
            edges.remove(&l);
            edges.insert(key(p, q), Edge { a: p.min(q), b: p.max(q), ..x });
            ends.get_mut(&p).unwrap().iter_mut().filter(|w| **w == v).for_each(|w| *w = q);
            ends.get_mut(&q).unwrap().iter_mut().filter(|w| **w == v).for_each(|w| *w = p);
            gone.insert(v);
        }
        if !gone.is_empty() {
            faces.iter_mut().flat_map(|f| &mut f.loops).for_each(|l| l.retain(|v| !gone.contains(v)));
        }

        let mut m = Model::default();
        let mut ids: HashMap<u32, u32> = HashMap::new();
        let mut order: Vec<Edge> = edges.into_values().collect();
        order.sort_unstable_by_key(|e| (e.a, e.b));
        for e in order {
            let [a, b] = [e.a, e.b].map(|v| *ids.entry(v).or_insert_with(|| m.push_vertex(self.graph.at(v))));
            m.add_edge_like(a, b, e);
        }
        for Part { loops, f, n, .. } in faces {
            let loops: Vec<Vec<u32>> = loops.iter().map(|l| l.iter().map(|v| ids[v]).collect()).collect();
            if loops.iter().any(|l| l.len() < 3) {
                return None;
            }
            m.faces.push(Some(Face { loops, n, color: f.color, hidden: f.hidden, tag: f.tag }));
        }
        m.renumber_curves(1);
        // Points within the tolerance of each other have become one, which may have bent a face.
        let all: HashSet<u32> = m.verts().map(|v| v.0).collect();
        m.drag(&all, &DAffine3::IDENTITY);
        m.sound().then_some(m)
    }
}

impl Region {
    fn sides(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        sides(&self.loops)
    }
}

fn sides(loops: &[Vec<u32>]) -> impl Iterator<Item = (u32, u32)> + '_ {
    loops.iter().flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])))
}

impl Model {
    /// Every edge is walked as often one way as the other.
    fn sound(&self) -> bool {
        let mut sum: HashMap<(u32, u32), i32> = HashMap::new();
        for (_, f) in self.faces() {
            for (a, b) in sides(&f.loops) {
                *sum.entry(key(a, b)).or_default() += if a < b { 1 } else { -1 };
            }
        }
        sum.values().all(|n| *n == 0)
    }
}

#[cfg(test)]
mod tests;
