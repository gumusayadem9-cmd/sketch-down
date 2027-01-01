//! Push/pull: extruding a face along its normal.

use super::*;

/// What becomes of the face that is pushed or pulled.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Pull {
    /// It moves, and the walls next to it grow or shrink.
    #[default]
    Move,
    /// It stays where it is; a new volume starts from it.
    Keep,
    /// It moves and drags its neighbours along, without making new walls.
    Stretch,
}

#[derive(Clone, Copy, Debug)]
pub struct Pushed {
    /// The face at its new place, unless it met another one.
    pub face: Option<u32>,
    /// How far it really went along its original normal.
    pub dist: f64,
    /// Something was in the way before the requested distance.
    pub limited: bool,
}

/// Kept between a moving face and what it must not touch.
const GAP: f64 = 100.0 * EPS;

/// The surroundings of a face, as far as extruding it is concerned.
struct Place {
    /// A point well inside the face.
    p: DVec3,
    /// Material on the side opposite to the normal, and on the normal's side.
    behind: bool,
    front: bool,
    /// Faces bounding material, without partitions between two volumes.
    shell: HashSet<u32>,
    /// Faces between two volumes.
    inner: HashSet<u32>,
    /// Faces that do not cancel out with a new wall: partitions and loose sheets.
    sheets: HashSet<u32>,
}

/// The nearest obstacle in the way of a face.
struct Ahead {
    /// Distance to a parallel face, which can be reached and cut through.
    flat: f64,
    /// Distance to anything slanted.
    slant: f64,
}

impl Model {
    #[cfg(test)]
    pub fn push_pull(&mut self, id: u32, dist: f64) -> Option<u32> {
        self.push(id, dist, Pull::Move)?.face
    }

    /// Part of a rounded surface, which cannot be extruded as a whole.
    pub fn is_curved(&self, id: u32) -> bool {
        self.face(id).is_some_and(|f| self.face_edges(f).any(|e| self.edge(e).is_some_and(|e| e.soft)))
    }

    /// Faces of closed shells: what is left after repeatedly removing faces with a free edge.
    pub(super) fn closed_faces(&self) -> HashSet<u32> {
        let mut users: Vec<Vec<u32>> = vec![vec![]; self.edges.len()];
        let mut left = HashSet::new();
        for (i, f) in self.faces() {
            left.insert(i);
            self.face_edges(f).for_each(|e| users[e as usize].push(i));
        }
        let mut todo: Vec<u32> = users.iter().filter(|u| u.len() == 1).map(|u| u[0]).collect();
        while let Some(i) = todo.pop() {
            if !left.remove(&i) {
                continue;
            }
            for e in self.face_edges(self.face(i).unwrap()) {
                let u = &mut users[e as usize];
                u.retain(|x| *x != i);
                if let [last] = u[..] {
                    todo.push(last);
                }
            }
        }
        left
    }
    /// Those of the given faces that separate two volumes.
    fn partitions(&self, closed: &HashSet<u32>) -> HashSet<u32> {
        let mut uses = vec![0u8; self.edges.len()];
        for &f in closed {
            self.face_edges(self.face(f).unwrap()).for_each(|e| uses[e as usize] = uses[e as usize].saturating_add(1));
        }
        if uses.iter().all(|u| *u < 3) {
            return HashSet::new();
        }
        closed.iter().copied().filter(|&f| self.face_edges(self.face(f).unwrap()).all(|e| uses[e as usize] > 2)).collect()
    }
    /// Whether a ray crosses the shell an odd number of times, starting off its faces.
    fn odd(&self, shell: &HashSet<u32>, but: Option<u32>, p: DVec3, d: DVec3) -> bool {
        let ray = Ray { o: p, d };
        let hit = |i: &&u32| Some(**i) != but && self.hit(self.face(**i).unwrap(), &ray).is_some_and(|t| t > EPS);
        shell.iter().filter(hit).count() % 2 == 1
    }
    /// The outer faces of closed volumes.
    pub(super) fn solid_shell(&self) -> HashSet<u32> {
        let closed = self.closed_faces();
        let inner = self.partitions(&closed);
        closed.difference(&inner).copied().collect()
    }
    /// Whether a point lies within one of the volumes bounded by `shell`.
    pub(super) fn within(&self, shell: &HashSet<u32>, p: DVec3) -> bool {
        // An arbitrary direction, so that the ray does not run along edges.
        self.odd(shell, None, p, DVec3::new(0.3713, 0.2371, 0.8977).normalize())
    }

    fn place(&self, id: u32, p: DVec3) -> Place {
        let f = self.face(id).unwrap();
        let closed = self.closed_faces();
        let solid = closed.contains(&id);
        // An open box still behaves like one, but separate sheets do not count.
        let mut shell = if solid { closed.clone() } else { self.around(id, &closed) };
        let inner = self.partitions(&closed);
        shell.retain(|i| !inner.contains(i));
        let mut behind = self.odd(&shell, Some(id), p, -f.n);
        let front = self.odd(&shell, Some(id), p, f.n);
        // Shells within shells can defeat counting; then the normal decides.
        behind |= solid && !front;
        let sheets = self.faces().map(|x| x.0).filter(|i| !shell.contains(i) && (inner.contains(i) || !closed.contains(i))).collect();
        Place { p, behind, front, shell, inner, sheets }
    }
    /// Faces reachable from `id` across edges, except through `closed` ones.
    fn around(&self, id: u32, closed: &HashSet<u32>) -> HashSet<u32> {
        let ef = self.edge_faces();
        let (mut seen, mut todo) = (HashSet::from([id]), vec![id]);
        while let Some(i) = todo.pop() {
            for e in self.face_edges(self.face(i).unwrap()) {
                for &g in &ef[&e] {
                    if !closed.contains(&g) && seen.insert(g) {
                        todo.push(g);
                    }
                }
            }
        }
        seen
    }

    /// What a face meets when it moves along the unit vector `dir`.
    fn ahead(&self, id: u32, dir: DVec3, faces: impl Iterator<Item = u32>) -> Ahead {
        let f = self.face(id).unwrap();
        let (b, h0) = (self.plane(f).basis(), self.v(f.loops[0][0]).dot(dir));
        let own = tris2(self, f, &b);
        let (lo, hi) = own.iter().flatten().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
        let mut out = Ahead { flat: f64::INFINITY, slant: f64::INFINITY };
        for g in faces.filter(|g| *g != id).filter_map(|g| self.face(g)) {
            let k = g.n.dot(dir);
            // Walls along the way have no extent across it.
            if k.abs() < 1e-6 {
                continue;
            }
            let (mut a, mut z, mut top) = (DVec2::INFINITY, DVec2::NEG_INFINITY, f64::NEG_INFINITY);
            for &v in &g.loops[0] {
                let q = b.to2(self.v(v));
                (a, z, top) = (a.min(q), z.max(q), top.max(self.v(v).dot(dir) - h0));
            }
            if top < EPS || a.cmpge(hi).any() || z.cmple(lo).any() {
                continue;
            }
            let d = self.plane(g).d;
            // Height of the other face's plane above a point of this one.
            let height = |q: DVec2| (d - g.n.dot(b.o + b.u * q.x + b.v * q.y)) / k;
            let shared = tris2(self, g, &b)
                .iter()
                .flat_map(|t| own.iter().map(move |o| clip(t, o)))
                .filter(|c| c.len() > 2 && area2(c) > 1e-9)
                .flatten()
                .map(height)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
            if shared.1 < EPS {
                continue;
            }
            let near = shared.0.max(0.0);
            if k.abs() > 1.0 - 1e-10 {
                out.flat = out.flat.min(near);
            } else {
                out.slant = out.slant.min(near);
            }
        }
        out
    }

    /// Extrudes a face along its normal, as far as possible up to `dist`. Carving, cutting
    /// through and extending existing walls all follow from toggling the swept walls into
    /// their planes. None when nothing can happen.
    pub fn push(&mut self, id: u32, dist: f64, how: Pull) -> Option<Pushed> {
        let f = self.face(id)?;
        let bb = self.plane(f).basis();
        let inner = interior_point(&self.loops2(f, &bb))?;
        let at = self.place(id, bb.o + bb.u * inner.x + bb.v * inner.y);
        if dist.abs() < EPS {
            return None;
        }
        let dir = f.n * dist.signum();
        let into = if dist < 0.0 { at.behind } else { at.front };
        let mut far = dist.abs();
        if how == Pull::Stretch {
            if into {
                let near = self.touching(id);
                let a = self.ahead(id, dir, at.shell.iter().copied().filter(|g| !near.contains(g)));
                far = far.min(a.flat.min(a.slant) - GAP);
            }
            return self.carry(id, dir * far, dist);
        }
        if into {
            let a = self.ahead(id, dir, at.shell.iter().chain(&at.inner).copied());
            if a.slant < GAP && how == Pull::Move && !(at.behind && at.front) {
                return self.slide(id, dist, &at);
            }
            far = far.min(a.flat).min(a.slant - GAP);
        }
        if far < EPS {
            return None;
        }
        let d = far * dist.signum();
        let face = self.extrude(id, d, how == Pull::Keep, &at);
        Some(Pushed { face, dist: d, limited: far < dist.abs() - EPS })
    }

    fn extrude(&mut self, id: u32, d: f64, keep: bool, at: &Place) -> Option<u32> {
        let f = self.face(id)?.clone();
        let (attached, between) = (at.behind || at.front, at.behind && at.front);
        // Outward normal of the solid.
        let out = if at.front && !at.behind { -f.n } else { f.n };
        let shift = f.n * d;
        let grows = shift.dot(out) > 0.0;
        let cap_n = if attached { out } else { f.n * d.signum() };
        // Both sides of what is moved or added here are material: nothing cancels out.
        let union = keep || between;

        // Contours around `out`.
        let mut ids = f.loops.clone();
        if out != f.n {
            ids.iter_mut().for_each(|l| l.reverse());
        }
        let ef = self.edge_faces();
        let lines: Vec<(DVec3, DVec3)> = self.edges().filter(|(i, _)| !ef.contains_key(i)).map(|(_, e)| (self.v(e.a), self.v(e.b))).collect();
        // A line that divides a wall right up to the face goes on dividing it.
        let divided: HashSet<u32> = if grows {
            let own: HashSet<u32> = f.loops.iter().flatten().copied().collect();
            let up = shift.normalize();
            self.edges()
                .filter(|(i, _)| ef.get(i).is_some_and(|f| f.len() > 1))
                .flat_map(|(_, e)| [(e.a, e.b), (e.b, e.a)])
                .filter(|(a, b)| own.contains(a) && (self.v(*b) - self.v(*a)).normalize().dot(up) < -1.0 + 1e-10)
                .map(|x| x.0)
                .collect()
        } else {
            HashSet::new()
        };
        let body = self.around(id, &HashSet::new());
        let body: HashSet<u32> = body.iter().filter_map(|&g| self.face(g)).flat_map(|g| g.loops.iter().flatten().copied()).collect();
        let corners: Vec<(u32, DVec3)> = f.loops.iter().flatten().map(|&v| (v, self.v(v) + shift)).collect();
        let mut touched = vec![];
        let mut ends: HashSet<u32> = f.loops.iter().flatten().copied().collect();
        let mut walls: Vec<(Plane, Vec<Patch>)> = vec![];
        let mut edges = vec![];
        // The far end of a curve is a curve of its own.
        let first = self.next_group();
        let mut copies: HashMap<u32, u32> = HashMap::new();
        for l in &ids {
            let n = l.len();
            let side: Vec<Option<u32>> = (0..n).map(|i| self.lookup.get(&key(l[i], l[(i + 1) % n])).copied()).collect();
            let curved: Vec<(u32, bool)> = side.iter().map(|e| e.and_then(|e| self.edge(e)).map_or((0, false), |e| (e.group, e.curve))).collect();
            for i in 0..n {
                let (a, b) = (self.v(l[i]), self.v(l[(i + 1) % n]));
                let across = (b - a).cross(out).normalize();
                // A wall that merely gets longer keeps its colour.
                let longer = side[i].and_then(|e| ef.get(&e)).into_iter().flatten().find(|&&g| {
                    let g = self.face(g).unwrap();
                    grows && g.n.dot(across) > 1.0 - 1e-10 && self.plane(g).contains(a + shift)
                });
                let color = longer.map_or(f.color, |&g| self.face(g).unwrap().color);
                let wall = Patch {
                    loops: vec![vec![a, b, b + shift, a + shift]],
                    n: if attached && !grows { -across } else { across },
                    color,
                    union,
                };
                let pl = Plane::new(a, wall.n);
                // Where a moving face has no neighbour, as at the rim of an open box, none appears.
                let bare = attached && !keep && side[i].is_some_and(|e| ef[&e].len() == 1);
                match walls.iter_mut().find(|w| w.0.same(&pl)) {
                    _ if bare => {}
                    Some(w) => w.1.push(wall),
                    None => walls.push((pl, vec![wall])),
                }
                let (curve, round) = curved[i];
                edges.push((a, a + shift, round && curve > 0 && curved[i] == curved[(i + n - 1) % n], 0, false));
                let next = first + copies.len() as u32;
                let group = if curve > 0 { *copies.entry(curve).or_insert(next) } else { 0 };
                edges.push((a + shift, b + shift, false, group, round));
                if !keep {
                    touched.push((a, b));
                }
                if !divided.contains(&l[i]) {
                    touched.push((a, a + shift));
                }
                touched.push((a + shift, b + shift));
            }
        }
        let cap = |n, union| Patch {
            loops: ids.iter().map(|l| l.iter().map(|&v| self.v(v) + shift).collect()).collect(),
            n,
            color: f.color,
            union,
        };
        let (new_cap, flat) = (cap(cap_n, union), cap(cap_n, true));

        if attached {
            if !keep {
                self.faces[id as usize] = None;
            }
        } else if f.n.dot(cap_n) > 0.0 {
            // What stays behind closes the new solid.
            self.turn(id);
        }
        let mut rim = vec![];
        for (a, b, soft, group, round) in edges {
            let made = self.with_pen(group, |m| m.insert_segment(a, b, soft, round));
            ends.extend(made.iter().filter_map(|&e| self.edge(e)).flat_map(|e| [e.a, e.b]));
            if !soft {
                rim.extend(made);
            }
        }
        let none = HashSet::new();
        for (pl, patches) in walls {
            self.replan_over(&pl, &none, &patches, &at.sheets);
        }
        let top = Plane::new(new_cap.loops[0][0], cap_n);
        self.replan_over(&top, &none, &[new_cap], &at.sheets);
        if attached && !grows {
            // Pushed flat against the other side, a solid leaves a sheet rather than nothing,
            // but not where only a part of it is gone.
            let used = self.edge_faces();
            if !rim.iter().any(|e| used.contains_key(e)) && !self.faces().any(|(_, g)| g.loops.iter().flatten().any(|v| body.contains(v))) {
                self.replan(&top, &none, &[flat]);
            }
        }
        self.tidy(&touched, ends);
        // What was drawn on a wall goes with the part of the wall that is gone.
        let used = self.edge_faces();
        let bare = self.edges().filter(|(i, e)| {
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            !used.contains_key(i) && !lines.iter().any(|&(a, b)| on_segment(m, a, b))
        });
        let bare: HashSet<u32> = bare.map(|x| x.0).collect();
        if !bare.is_empty() {
            self.erase_edges(&bare);
        }
        // To whatever holds on to them, corners that went with the face have moved.
        for (v, to) in corners {
            if let (false, Some(new)) = (self.has_vertex(v), self.vertex_at(to)) {
                self.welded.insert(v, new);
            }
        }

        let q = at.p + shift;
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

    /// Drops edges along `touched` that no longer separate anything, then vertices
    /// among `ends` (and those edges' own) that merely subdivide an edge.
    pub(super) fn tidy(&mut self, touched: &[(DVec3, DVec3)], mut ends: HashSet<u32>) {
        let ef = self.edge_faces();
        let mut gone = HashSet::new();
        for (i, e) in self.edges() {
            let redundant = match ef.get(&i).map_or(&[][..], |f| &f[..]) {
                [] => true,
                &[x, y] if x != y => {
                    let (x, y) = (self.face(x).unwrap(), self.face(y).unwrap());
                    let p = self.plane(x);
                    Paints::joins(x.color, y.color, x.n) && x.n.dot(y.n) > 0.0 && y.loops[0].iter().all(|&v| p.contains(self.v(v)))
                }
                _ => false,
            };
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            if redundant && touched.iter().any(|&(a, b)| on_segment(m, a, b)) {
                gone.insert(i);
                ends.extend([e.a, e.b]);
            }
        }
        self.erase_edges(&gone);
        for v in ends {
            self.dissolve(v);
        }
        self.sweep_orphans();
    }

    fn touching(&self, id: u32) -> HashSet<u32> {
        let own: HashSet<u32> = self.face(id).into_iter().flat_map(|f| f.loops.iter().flatten().copied()).collect();
        self.faces().filter(|(_, g)| g.loops.iter().flatten().any(|v| own.contains(v))).map(|x| x.0).collect()
    }

    /// Moves a face with everything attached to it.
    fn carry(&mut self, id: u32, by: DVec3, wanted: f64) -> Option<Pushed> {
        let f = self.face(id)?;
        let (n, far) = (f.n, by.dot(f.n));
        let moves = f.loops.iter().flatten().map(|&v| (v, by)).collect();
        if far * wanted <= 0.0 || far.abs() < EPS {
            return None;
        }
        self.displace(moves);
        let face = self.face(id).is_some_and(|f| f.n.dot(n) > 1.0 - 1e-9).then_some(id);
        Some(Pushed { face, dist: far, limited: far.abs() < wanted.abs() - EPS })
    }
    fn displace(&mut self, moves: HashMap<u32, DVec3>) {
        for (&v, &by) in &moves {
            if let Some(Some(p)) = self.verts.get_mut(v as usize) {
                *p += by;
            }
        }
        // Welds, refreshes normals and folds what is no longer flat.
        self.transform(&moves.into_keys().collect(), &DAffine3::IDENTITY);
    }

    /// Pushes a face below which the solid gets narrower: it slides down between the
    /// slanted walls, which straight new walls would only pierce.
    fn slide(&mut self, id: u32, dist: f64, at: &Place) -> Option<Pushed> {
        let f = self.face(id)?.clone();
        let mut slopes: HashMap<u32, Vec<DVec3>> = f.loops.iter().flatten().map(|&v| (v, vec![])).collect();
        for &g in at.shell.iter().chain(&at.inner).filter(|g| **g != id) {
            let g = self.face(g)?;
            for v in g.loops.iter().flatten() {
                if let Some(l) = slopes.get_mut(v) {
                    l.push(g.n);
                }
            }
        }
        // How each corner moves per unit of distance: staying on every wall it touches.
        let mut speed = HashMap::new();
        for (v, normals) in slopes {
            let (mut x, mut dirs) = (f.n * dist.signum(), vec![f.n]);
            for n in normals {
                let rest = n - dirs.iter().map(|e| *e * n.dot(*e)).sum::<DVec3>();
                if rest.length() < 1e-6 {
                    if n.dot(x).abs() > 1e-6 {
                        return None;
                    }
                    continue;
                }
                let e = rest.normalize();
                x -= e * (n.dot(x) / n.dot(e));
                dirs.push(e);
            }
            speed.insert(v, x);
        }
        let near = self.touching(id);
        let a = self.ahead(id, f.n * dist.signum(), at.shell.iter().copied().filter(|g| !near.contains(g)));
        let mut far = dist.abs().min(a.flat.min(a.slant) - GAP);
        for l in &f.loops {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let e = self.v(b) - self.v(a);
                let shrink = -(speed[&b] - speed[&a]).dot(e.normalize());
                if shrink > 1e-9 {
                    far = far.min((e.length() - GAP) / shrink);
                }
            }
        }
        if far < EPS {
            return None;
        }
        self.displace(speed.into_iter().map(|(v, x)| (v, x * far)).collect());
        let face = self.face(id).is_some().then_some(id);
        Some(Pushed { face, dist: far * dist.signum(), limited: far < dist.abs() - EPS })
    }
}

/// Triangles of a face seen along the basis' normal, all counterclockwise.
fn tris2(m: &Model, f: &Face, b: &Basis) -> Vec<[DVec2; 3]> {
    m.triangles(f)
        .into_iter()
        .map(|t| {
            let [x, y, z] = t.map(|v| b.to2(m.v(v)));
            if (y - x).perp_dot(z - x) < 0.0 { [x, z, y] } else { [x, y, z] }
        })
        .collect()
}
/// The common part of two counterclockwise triangles.
fn clip(a: &[DVec2; 3], b: &[DVec2; 3]) -> Vec<DVec2> {
    let mut out = a.to_vec();
    for i in 0..3 {
        let (p, d) = (b[i], b[(i + 1) % 3] - b[i]);
        let side = |q: DVec2| d.perp_dot(q - p);
        let from = std::mem::take(&mut out);
        for j in 0..from.len() {
            let (q, r) = (from[j], from[(j + 1) % from.len()]);
            let (s, t) = (side(q), side(r));
            if s >= 0.0 {
                out.push(q);
            }
            if (s >= 0.0) != (t >= 0.0) {
                out.push(q + (r - q) * (s / (s - t)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// A model with one box face replaced after scaling its top about the middle.
    fn frustum(k: f64) -> Model {
        let mut m = cube();
        let top: HashSet<u32> = m.verts().filter(|v| v.1.z > 1.).map(|v| v.0).collect();
        let c = p(1., 1., 2.);
        m.transform(&top, &(DAffine3::from_translation(c) * DAffine3::from_scale(p(k, k, 1.)) * DAffine3::from_translation(-c)));
        m
    }
    fn down(m: &Model, x: f64, y: f64) -> u32 {
        look(m, p(x, y, 9.), p(x, y, 0.))
    }
    /// Only what bounds a volume, without partitions.
    fn hull(m: &Model) -> Model {
        m.extract(&m.solid_shell(), &HashSet::new())
    }

    fn outline(m: &mut Model, c: [DVec3; 4]) {
        m.draw(&[(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])], false);
    }
    fn closed(m: &Model, volume: f64) {
        let ef = m.edge_faces();
        assert!(m.edges().all(|(i, _)| ef.get(&i).is_some_and(|f| f.len() == 2)), "open, or with loose lines");
        solid(m, volume);
    }

    #[test]
    fn what_was_drawn_on_a_wall_goes_with_it() {
        let mut m = cube();
        outline(&mut m, [p(2., 0.5, 0.2), p(2., 1., 0.2), p(2., 1., 1.), p(2., 0.5, 1.)]);
        let bottom = look(&m, p(1., 1.5, -5.), p(1., 1.5, 0.));
        m.push_pull(bottom, -0.5);
        assert!(m.edges().all(|(_, e)| m.v(e.a).z > 0.49 && m.v(e.b).z > 0.49), "lines are left in the air");
        let ef = m.edge_faces();
        assert!(m.edges().all(|(i, _)| ef.contains_key(&i)));
    }

    #[test]
    fn carving_from_a_hole_to_the_rim() {
        // A niche in the far wall, whose floor then goes down through the bottom.
        let mut m = cube();
        outline(&mut m, [p(0.5, 2., 0.5), p(1.5, 2., 0.5), p(1.5, 2., 1.5), p(0.5, 2., 1.5)]);
        let niche = look(&m, p(1., 9., 1.), p(1., 2., 1.));
        m.push_pull(niche, -1.);
        closed(&m, 7.);
        let floor = look(&m, p(1., 1.5, 1.), p(1., 1.5, 0.));
        m.push_pull(floor, -0.5);
        closed(&m, 6.5);
    }

    #[test]
    fn a_part_pushed_away_leaves_no_sheet() {
        // A tower on a slab; the slab is pushed up into nothing.
        let mut m = cube();
        outline(&mut m, [p(0.5, 0.5, 2.), p(1., 0.5, 2.), p(1., 1., 2.), p(0.5, 1., 2.)]);
        let around = down(&m, 1.5, 1.5);
        m.push_pull(around, -1.);
        closed(&m, 4.25);
        let bottom = look(&m, p(1.5, 1.5, -5.), p(1.5, 1.5, 0.));
        m.push_pull(bottom, -1.);
        closed(&m, 0.25);
    }

    #[test]
    fn slanted_neighbours() {
        // Narrower at the top: straight walls are added or sunk.
        let whole = 14. / 3.;
        let m = frustum(0.5);
        solid(&m, whole);
        for (d, v, faces) in [(1.0, whole + 1.0, 10), (-1.0, whole - 1.0, 10)] {
            let mut m = m.clone();
            let t = down(&m, 1.03, 0.98);
            assert!(!m.push(t, d, Pull::Move).unwrap().limited);
            solid(&m, v);
            assert_eq!(count(&m).2, faces);
        }
        // Wider at the top: the face slides down between the slopes.
        let m = frustum(2.0);
        solid(&m, (4. + 16. + 8.) * 2. / 3.);
        let mut low = m.clone();
        let t = down(&low, 1.03, 0.98);
        low.push(t, -1.0, Pull::Move).unwrap();
        solid(&low, (4. + 9. + 6.) / 3.);
        assert_eq!(count(&low), (8, 12, 6));
        let mut high = m;
        high.push(t, 1.0, Pull::Move).unwrap();
        solid(&high, (4. + 16. + 8.) * 2. / 3. + 16.);
    }

    #[test]
    fn a_wedge_can_be_pushed_from_its_wide_side() {
        // Its slanted underside meets the top in an edge.
        let mut m = cube();
        let v: HashSet<u32> = m.verts().filter(|v| v.1.z < 1. && v.1.x > 1.).map(|v| v.0).collect();
        m.translate(&v, p(0., 0., 2.));
        solid(&m, 4.0);
        let t = down(&m, 0.4, 0.98);
        let r = m.push(t, -1.0, Pull::Move).unwrap();
        assert!(!r.limited);
        solid(&m, 1.0);
        let r = m.push(r.face.unwrap(), -5.0, Pull::Move).unwrap();
        assert!(r.limited && r.dist > -1.0 && r.dist < -0.99);
    }

    #[test]
    fn stretching_drags_the_slopes() {
        let mut m = frustum(0.5);
        let t = down(&m, 1.03, 0.98);
        m.push(t, 1.0, Pull::Stretch).unwrap();
        assert_eq!(count(&m), (8, 12, 6));
        solid(&m, (4. + 1. + 2.) * 3. / 3.);
        // It stops before the solid is flattened.
        let r = m.push(t, -9.0, Pull::Stretch).unwrap();
        assert!(r.limited && r.dist > -3.0);
        assert_eq!(count(&m), (8, 12, 6));
        assert!(m.volume().unwrap() < 0.02);
    }

    #[test]
    fn faces_with_several_holes() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 6., 2., 0.);
        for x in [0.5, 2.5, 4.5] {
            rect(&mut m, x, 0.5, x + 1., 1.5, 0.);
            let f = down(&m, x + 0.5, 0.9);
            m.erase_faces([f]);
        }
        let f = down(&m, 0.2, 0.3);
        assert_eq!(m.face(f).unwrap().loops.len(), 4);
        let t = m.push(f, 1.0, Pull::Move).unwrap().face.unwrap();
        solid(&m, 9.0);
        let t = m.push(t, 1.0, Pull::Move).unwrap().face.unwrap();
        solid(&m, 18.0);
        assert_eq!(count(&m), (32, 48, 18));
        m.push(t, -1.5, Pull::Move).unwrap();
        solid(&m, 4.5);
    }

    #[test]
    fn a_region_around_an_island() {
        let mut m = cube();
        rect(&mut m, 0.5, 0.5, 1.5, 1.5, 2.);
        rect(&mut m, 0.7, 0.7, 1.3, 1.3, 2.);
        let outer = down(&m, 0.2, 0.3);
        assert_eq!(m.face(outer).unwrap().loops.len(), 2);
        for (d, v) in [(1.0, 11.0), (-1.0, 5.0), (-2.0, 2.0)] {
            let mut m = m.clone();
            m.push(outer, d, Pull::Move).unwrap();
            solid(&m, v);
            // The ring between the two rectangles, down and up again.
            let ring = down(&m, 0.55, 1.03);
            let t = m.push(ring, -0.5, Pull::Move).unwrap().face.unwrap();
            solid(&m, v - 0.32);
            m.push(t, 0.5, Pull::Move).unwrap();
            solid(&m, v);
        }
    }

    #[test]
    fn a_divided_wall_stays_divided() {
        let mut m = cube();
        m.draw(&[(p(1., 0., 0.), p(1., 0., 2.))], false);
        assert_eq!(count(&m), (10, 15, 7));
        let t = down(&m, 1.03, 0.98);
        let t = m.push(t, 1.0, Pull::Move).unwrap().face.unwrap();
        solid(&m, 12.0);
        assert_eq!(count(&m), (10, 15, 7));
        m.push(t, -2.0, Pull::Move).unwrap();
        solid(&m, 4.0);
        assert_eq!(count(&m), (10, 15, 7));
        // Without the line reaching the edge there is nothing to go on.
        let mut m = cube();
        m.draw(&[(p(1., 0., 0.), p(1., 0., 1.))], false);
        let t = down(&m, 1.03, 0.98);
        m.push(t, 1.0, Pull::Move).unwrap();
        assert_eq!(count(&m).2, 6);
    }

    #[test]
    fn longer_walls_keep_their_colours() {
        let mut m = cube();
        let (red, blue) = (Some([255, 0, 0].into()), Some([0, 0, 255].into()));
        let wall = look(&m, p(1.03, -9., 0.98), p(1.03, 0., 0.98));
        m.paint(wall, red);
        let t = down(&m, 1.03, 0.98);
        m.paint(t, blue);
        m.push(t, 1.0, Pull::Move).unwrap();
        assert_eq!(count(&m), (8, 12, 6));
        let colours: Vec<_> = m.faces().filter_map(|(_, f)| f.color.front).collect();
        assert!(colours.len() == 2 && m.faces().any(|(_, f)| f.color.front == red && (m.area(f) - 6.).abs() < 1e-9));
    }

    #[test]
    fn sheets_nearby_do_not_confuse() {
        // Below a box, not touching it.
        let mut m = cube();
        rect(&mut m, -3., -3., 5., 5., -1.);
        let t = down(&m, 1.03, 0.98);
        m.push(t, -0.5, Pull::Move).unwrap();
        solid(&hull(&m), 6.0);
        // Pushed all the way it stops at the box's own floor.
        let mut n = m.clone();
        let t = down(&m, 1.03, 0.98);
        assert!(n.push(t, -5.0, Pull::Move).unwrap().limited);
        assert_eq!(count(&n), (8, 8, 2));

        // Standing on its edge: the wall that rises there takes the sheet in.
        for (up, left) in [(0.5, 1.0), (1.0, 0.0), (2.0, 0.0)] {
            let mut m = cube();
            ring(&mut m, &[p(0., 0., 2.), p(2., 0., 2.), p(2., 0., 3.), p(0., 0., 3.)], false);
            assert_eq!(count(&m).2, 7);
            let t = down(&m, 1.03, 0.98);
            m.push(t, up, Pull::Move).unwrap();
            solid(&hull(&m), 8.0 + 4.0 * up);
            let loose: f64 = m.faces().filter(|(i, _)| !m.solid_shell().contains(i)).map(|(_, f)| m.area(f)).sum();
            assert!((loose - left).abs() < 1e-9, "{loose}");
        }

        // A sheet lying flush with a side, pulled up along it, becomes one body with the box.
        let mut m = cube();
        rect(&mut m, 2., 0., 4., 2., 0.);
        let f = down(&m, 3.03, 0.98);
        m.push(f, 1.0, Pull::Move).unwrap();
        solid(&m, 12.0);
        assert_eq!(count(&m).2, 8);
    }

    #[test]
    fn an_open_box_still_has_walls() {
        let mut m = cube();
        let t = down(&m, 1.03, 0.98);
        m.erase_faces([t]);
        let w = look(&m, p(1.03, -9., 0.98), p(1.03, 0., 0.98));
        m.push(w, 1.0, Pull::Move).unwrap();
        assert_eq!(count(&m), (8, 12, 5));
        assert_eq!(m.bounds(), Some((p(0., -1., 0.), p(2., 2., 2.))));
    }

    #[test]
    fn stacking_storeys() {
        let mut m = cube();
        let t = down(&m, 1.03, 0.98);
        let t = m.push(t, 1.0, Pull::Keep).unwrap().face.unwrap();
        assert_eq!(count(&m), (12, 20, 11));
        let t = m.push(t, 1.0, Pull::Keep).unwrap().face.unwrap();
        assert_eq!(count(&m), (16, 28, 16));
        solid(&hull(&m), 16.0);
        // The upper storey can be lowered to the floor below it, but not through.
        let r = m.push(t, -3.0, Pull::Move).unwrap();
        assert!(r.limited && (r.dist + 1.0).abs() < 1e-9);
        assert_eq!(count(&m), (12, 20, 11));
        // A partition can be moved up and down.
        let floor = m.partitions(&m.closed_faces()).into_iter().next().unwrap();
        m.push(floor, -0.5, Pull::Move).unwrap();
        assert_eq!(count(&m), (12, 20, 11));
        let floor = m.partitions(&m.closed_faces()).into_iter().next().unwrap();
        assert!((m.plane(m.face(floor).unwrap()).d.abs() - 1.5).abs() < 1e-9);
        solid(&hull(&m), 12.0);
    }

    #[test]
    fn cutting_stops_at_the_first_wall_met_anywhere() {
        // Half of the underside is 1 higher.
        let mut m = Model::default();
        rect(&mut m, 0., 0., 4., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.push(f, 2.0, Pull::Move).unwrap();
        rect(&mut m, 2., 0., 4., 2., 0.);
        let f = look(&m, p(3.1, 0.9, -9.), p(3.1, 0.9, 0.));
        m.push(f, -1.0, Pull::Move).unwrap();
        solid(&m, 12.0);
        // Most of the pushed area, and its middle, lies over the lower half.
        rect(&mut m, 0.5, 0.5, 2.5, 1.5, 2.);
        let t = down(&m, 1.1, 0.98);
        let r = m.push(t, -5.0, Pull::Move).unwrap();
        assert!(r.limited && (r.dist + 1.0).abs() < 1e-9);
        solid(&m, 10.0);
    }

    #[test]
    fn a_slanted_far_side_is_not_pierced() {
        let mut m = cube();
        let v: HashSet<u32> = m.verts().filter(|v| v.1.z < 1. && v.1.x > 1.).map(|v| v.0).collect();
        m.translate(&v, p(0., 0., 1.));
        solid(&m, 6.0);
        rect(&mut m, 0.5, 0.5, 1.5, 1.5, 2.);
        let t = down(&m, 1.03, 0.98);
        let r = m.push(t, -1.9, Pull::Move).unwrap();
        assert!(r.limited && r.dist < -1.24 && r.dist > -1.25, "{}", r.dist);
        solid(&m, 6.0 + r.dist);
    }

    #[test]
    fn pushed_flat_a_box_leaves_a_sheet() {
        let mut m = cube();
        let t = down(&m, 1.03, 0.98);
        let r = m.push(t, -2.0, Pull::Move).unwrap();
        assert!(!r.limited && r.face.is_some());
        assert_eq!(count(&m), (4, 4, 1));
        m.push(r.face.unwrap(), 1.0, Pull::Move).unwrap();
        solid(&m, 4.0);
    }

    #[test]
    fn only_rounded_faces_are_curved() {
        let mut m = Model::default();
        let ends: Vec<DVec3> = (0..12).map(|i| (i as f64 * std::f64::consts::TAU / 12.).sin_cos()).map(|(s, c)| p(c, s, 0.)).collect();
        ring(&mut m, &ends, true);
        let f = m.faces().next().unwrap().0;
        let t = m.push(f, 1.0, Pull::Move).unwrap().face.unwrap();
        assert!(!m.is_curved(t));
        assert_eq!(m.faces().filter(|(i, _)| m.is_curved(*i)).count(), 12);
        // Caps still work, and the sides stay smooth.
        m.push(t, 1.0, Pull::Move).unwrap();
        assert_eq!((count(&m), m.edges().filter(|(_, e)| e.soft).count()), ((24, 36, 14), 12));
    }
}
