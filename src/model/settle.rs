//! Joins faces that a move has laid on top of each other.

use super::*;

impl Model {
    /// Faces with corners that moved, or that moved ones were welded to, may have come to
    /// lie in the plane of others they overlap. Cuts them where they meet, so that every
    /// place is covered once.
    pub(super) fn settle(&mut self, ids: &HashSet<u32>, welded: &HashSet<u32>) {
        let met = self.overlaid(ids, welded);
        if met.is_empty() {
            return;
        }
        let moved = Marks::of(self.verts.len(), ids.iter().chain(welded));
        let closed = self.closed_faces();
        // Where parts of one or more solids have met; the space between them may be gone.
        let mut pressed: Vec<(Plane, [Vec<Vec<DVec3>>; 2])> = vec![];
        let mut planes: Vec<Plane> = vec![];
        for (pl, f, g) in met {
            let [x, y] = [f, g].map(|i| self.face(i).unwrap());
            if closed.contains(&f) && closed.contains(&g) && x.n.dot(y.n) < 0.0 {
                pressed.push((pl, [self.loops3(x), self.loops3(y)]));
            }
            if !planes.iter().any(|p| p.same(&pl)) {
                planes.push(pl);
            }
        }
        for i in 0..planes.len() {
            // Faces standing on a cut edge may now run back and forth along it.
            for p in self.cut_plane(&planes[i], &moved) {
                if !planes.iter().any(|q| q.same(&p)) {
                    planes.push(p);
                }
            }
        }
        for p in &planes {
            self.replan(p, &HashSet::new(), &[]);
        }
        self.drop_flaps(&pressed);
    }

    /// Pairs of faces that share a plane, may overlap, and did not move as one.
    fn overlaid(&self, ids: &HashSet<u32>, welded: &HashSet<u32>) -> Vec<(Plane, u32, u32)> {
        struct At {
            id: u32,
            pl: Plane,
            lo: DVec3,
            hi: DVec3,
            any: bool,
            all: bool,
        }
        let (held, met) = (Marks::of(self.verts.len(), ids), Marks::of(self.verts.len(), welded));
        let mut at: Vec<At> = self
            .faces()
            .map(|(id, f)| {
                let (lo, hi) = self.reach(&f.loops[..1]);
                let mut corners = f.loops.iter().flatten();
                let any = corners.clone().any(|v| held.contains(v) || met.contains(v));
                let all = corners.all(|v| held.contains(v) && !met.contains(v));
                At { id, pl: self.plane(f), lo, hi, any, all }
            })
            .collect();
        if at.iter().all(|f| f.all) || !at.iter().any(|f| f.any) {
            return vec![];
        }
        at.sort_by(|a, b| a.pl.d.abs().total_cmp(&b.pl.d.abs()));
        let boxes = Boxes::new(at.iter().map(|f| (f.lo, f.hi)).collect());
        let (mut out, mut found) = (vec![], vec![]);
        for f in at.iter().filter(|f| f.any) {
            boxes.touching(f.lo - EPS, f.hi + EPS, &mut found);
            for g in found.iter().map(|i| &at[*i as usize]).filter(|g| g.pl.d.abs() >= f.pl.d.abs() - EPS && g.pl.d.abs() <= f.pl.d.abs() + EPS) {
                let twice = g.any && g.id <= f.id;
                if twice || f.all && g.all || !f.pl.same(&g.pl) {
                    continue;
                }
                let shared = (f.hi.min(g.hi) - f.lo.max(g.lo)).to_array();
                if shared.iter().all(|&s| s > -EPS) && shared.iter().filter(|&&s| s > EPS).count() > 1 {
                    out.push((f.pl, f.id, g.id));
                }
            }
        }
        out
    }

    /// Cuts the edges in a plane where moved ones touch or cross them. Returns the planes
    /// of the faces along those that were cut.
    fn cut_plane(&mut self, pl: &Plane, moved: &Marks) -> Vec<Plane> {
        let on = |v: u32| pl.contains(self.v(v));
        let edges: Vec<(u32, Edge)> = self.edges().filter(|(_, e)| on(e.a) && on(e.b)).map(|(i, e)| (i, *e)).collect();
        let around = |e: &Edge| {
            let (a, b) = (self.v(e.a), self.v(e.b));
            (a.min(b), a.max(b))
        };
        let boxes = Boxes::new(edges.iter().map(|(_, e)| around(e)).collect());
        // All vertices, by number, for finding those already where edges cross.
        let mut ids: Vec<u32> = self.verts().map(|v| v.0).collect();
        let mut spots: Option<Spots> = None;
        let mut found = vec![];
        let mut cuts: Map<u32, Vec<u32>> = Map::default();
        for &(i, x) in edges.iter().filter(|(_, e)| moved.contains(&e.a) || moved.contains(&e.b)) {
            let (a, b) = (self.v(x.a), self.v(x.b));
            boxes.touching(a.min(b) - EPS, a.max(b) + EPS, &mut found);
            for &(j, y) in found.iter().map(|k| &edges[*k as usize]) {
                let (p, q) = (self.v(y.a), self.v(y.b));
                if i == j {
                    continue;
                }
                let inner = |v: u32, e: &Edge| v != e.a && v != e.b && on_segment(self.v(v), self.v(e.a), self.v(e.b));
                let mut touch = false;
                for (v, k, e) in [(x.a, j, &y), (x.b, j, &y), (y.a, i, &x), (y.b, i, &x)] {
                    if inner(v, e) {
                        cuts.entry(k).or_default().push(v);
                        touch = true;
                    }
                }
                if touch || [x.a, x.b].iter().any(|v| [y.a, y.b].contains(v)) {
                    continue;
                }
                let Some((s, t)) = segment_cross(a, b, p, q) else { continue };
                if s > 0.0 && s < 1.0 && t > 0.0 && t < 1.0 {
                    let p = p + (q - p) * t;
                    let spots = spots.get_or_insert_with(|| Spots::new(EPS, self.verts().map(|v| v.1).collect::<Vec<_>>().into_iter()));
                    let mut first = u32::MAX;
                    spots.around(p, |k| first = first.min(k));
                    let v = ids.get(first as usize).copied().unwrap_or_else(|| {
                        spots.add(p);
                        ids.push(self.push_vertex(p));
                        ids[ids.len() - 1]
                    });
                    cuts.entry(i).or_default().push(v);
                    cuts.entry(j).or_default().push(v);
                }
            }
        }
        let ef = self.edge_faces();
        let mut cuts: Vec<(u32, Vec<u32>)> = cuts.into_iter().collect();
        cuts.sort_unstable_by_key(|c| c.0);
        let mut beside = Marks::none(self.faces.len());
        cuts.iter().filter_map(|c| ef.get(&c.0)).flatten().for_each(|f| _ = beside.insert(*f));
        let mut out: Vec<Plane> = vec![];
        for f in beside.iter() {
            let p = self.plane(self.face(f).unwrap());
            if !out.iter().any(|q| q.same(&p)) {
                out.push(p);
            }
        }
        // An edge that comes to lie on another brings its faces along.
        let beside: Vec<u32> = beside.iter().collect();
        for (i, mut at) in cuts {
            // Already split as the rest of a longer edge it lay on.
            let Some(&e) = self.edge(i) else { continue };
            let from = self.v(e.a);
            at.sort_by(|&v, &w| self.v(v).distance(from).total_cmp(&self.v(w).distance(from)).then(v.cmp(&w)));
            at.dedup();
            let mut last = e.a;
            for v in at {
                self.split_edge_of(self.lookup[&key(last, e.b)], v, &beside);
                last = v;
            }
        }
        out
    }

    /// Removes what is left where two sides of a solid were pressed together: a face that
    /// sticks out without enclosing anything. A solid squashed altogether stays as a sheet.
    fn drop_flaps(&mut self, pressed: &[(Plane, [Vec<Vec<DVec3>>; 2])]) {
        if pressed.is_empty() {
            return;
        }
        let closed = self.closed_faces();
        let ef = self.edge_faces();
        let flap = |i: u32, f: &Face| {
            let pl = self.plane(f);
            !closed.contains(&i)
                && pressed.iter().any(|(p, sides)| {
                    let b = p.basis();
                    let flat = |l: &Vec<Vec<DVec3>>| -> Vec<Vec<DVec2>> { l.iter().map(|l| l.iter().map(|&q| b.to2(q)).collect()).collect() };
                    p.same(&pl)
                        && interior_point(&self.loops2(f, &b))
                            .is_some_and(|q| sides.iter().all(|s| inside(q, flat(s).iter().map(|l| &l[..]))))
                })
        };
        let mut left: HashSet<u32> = self.faces().filter(|(i, f)| flap(*i, f)).map(|x| x.0).collect();
        let flaps = left.clone();
        let mut gone = HashSet::new();
        while let Some(&first) = left.iter().next() {
            left.remove(&first);
            let (mut group, mut todo, mut held) = (vec![], vec![first], false);
            while let Some(f) = todo.pop() {
                group.push(f);
                for g in self.face_edges(self.face(f).unwrap()).filter_map(|e| ef.get(&e)).flatten() {
                    held |= !flaps.contains(g);
                    if left.remove(g) {
                        todo.push(*g);
                    }
                }
            }
            if held {
                gone.extend(group);
            }
        }
        let edges: HashSet<u32> = gone.iter().flat_map(|&f| self.edges_of_face(f)).collect();
        for &f in &gone {
            self.faces.take(f as usize);
        }
        let used = self.edge_faces();
        let bare: HashSet<u32> = edges.into_iter().filter(|e| !used.contains_key(e)).collect();
        self.erase_edges(&bare);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{count, cube, p, rect, solid};
    use super::*;

    fn at(m: &Model, f: impl Fn(DVec3) -> bool) -> HashSet<u32> {
        m.verts().filter(|v| f(v.1)).map(|v| v.0).collect()
    }
    fn covered_once(m: &Model) -> f64 {
        m.faces().filter(|(_, f)| f.n.z.abs() > 0.999).map(|(_, f)| m.area(f)).sum()
    }

    #[test]
    fn an_edge_dragged_to_the_ground() {
        // Inside the footprint: the front vanishes between the slope and the ground.
        let mut m = cube();
        m.translate(&at(&m, |q| q.y < 1. && q.z > 1.), p(0., 1., -2.));
        assert_eq!(count(&m), (6, 9, 5));
        solid(&m, 2.0);
        // Outside: the front lies next to the ground face.
        let mut m = cube();
        m.translate(&at(&m, |q| q.y < 1. && q.z > 1.), p(0., -1., -2.));
        solid(&m, 6.0);
        assert!((covered_once(&m) - 6.).abs() < 1e-9);
        // Squashed altogether.
        let mut m = cube();
        m.translate(&at(&m, |q| q.z > 1.), p(0., 0., -2.));
        assert_eq!(count(&m), (4, 4, 1));
    }

    #[test]
    fn sheets_and_solids_that_come_to_touch() {
        // A sheet moved over another: three parts, none covered twice.
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        rect(&mut m, 5., 1., 7., 3., 1.);
        m.translate(&at(&m, |q| q.x > 4.), p(-4., 0., -1.));
        assert_eq!(count(&m), (10, 12, 3));
        assert!((covered_once(&m) - 7.).abs() < 1e-9);
        // A folded sheet stays a sheet.
        let mut m = Model::default();
        rect(&mut m, 0., 0., 4., 1., 0.);
        m.draw(&[(p(2., 0., 0.), p(2., 1., 0.))], false);
        m.translate(&at(&m, |q| q.x > 3.), p(-3., 0., 0.));
        assert!((covered_once(&m) - 2.).abs() < 1e-9);
        // Boxes meeting keep a wall between them.
        let mut m = cube();
        rect(&mut m, 5., 0.5, 6., 1.5, 0.);
        let f = m.faces().find(|(_, f)| m.v(f.loops[0][0]).x > 4.).unwrap().0;
        m.push_pull(f, 1.);
        m.translate(&at(&m, |q| q.x > 4.), p(-3., 0., 0.5));
        assert_eq!(m.faces().count(), 12);
        assert_eq!(m.closed_faces().iter().count(), 12);
        let shared: f64 = m.faces().filter(|(_, f)| f.n.x.abs() > 0.99).map(|(_, f)| m.area(f)).sum();
        assert!((shared - 9.).abs() < 1e-9, "{shared}");
    }

    #[test]
    fn apart_nothing_changes() {
        let mut m = cube();
        rect(&mut m, 0.5, 0.5, 1.5, 1.5, 2.);
        let before = count(&m);
        m.translate(&at(&m, |q| q.x > 0.4 && q.x < 1.6), p(0.2, 0.1, 0.));
        assert_eq!(count(&m), before);
        solid(&m, 8.0);
    }
}
