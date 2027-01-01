//! Changing what edges and faces are to each other: dividing, welding, orienting.

use super::{Face, Model};
use std::collections::{HashMap, HashSet};

impl Model {
    /// Cuts an edge into `n` equal parts.
    pub fn divide(&mut self, edge: u32, n: usize) {
        let Some(e) = self.edge(edge) else { return };
        let (a, b) = (self.v(e.a), self.v(e.b));
        (1..n).for_each(|i| _ = self.add_vertex(a.lerp(b, i as f64 / n as f64)));
    }
    /// Turns curves and polygons into edges of their own.
    pub fn explode_curves(&mut self, ids: &HashSet<u32>) {
        for &i in ids {
            if let Some(Some(e)) = self.edges.get_mut(i as usize) {
                (e.group, e.curve) = (0, false);
            }
        }
    }
    /// Makes one curve of each string of edges. Where three or more meet, strings end.
    /// Returns how many there are of at least two edges.
    pub fn weld(&mut self, ids: &HashSet<u32>) -> usize {
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, e) in ids.iter().filter_map(|i| Some((*i, self.edge(*i)?))) {
            at.entry(e.a).or_default().push(i);
            at.entry(e.b).or_default().push(i);
        }
        let (mut seen, mut made) = (HashSet::new(), 0);
        let mut order: Vec<u32> = ids.iter().copied().collect();
        order.sort_unstable();
        for first in order {
            let (mut string, mut todo) = (vec![], vec![first]);
            while let Some(i) = todo.pop() {
                let Some(e) = self.edge(i).filter(|_| seen.insert(i)) else { continue };
                string.push(i);
                todo.extend([e.a, e.b].iter().map(|v| &at[v]).filter(|l| l.len() == 2).flatten());
            }
            if string.len() < 2 {
                continue;
            }
            let group = self.next_group();
            made += 1;
            for i in string {
                if let Some(Some(e)) = self.edges.get_mut(i as usize) {
                    (e.group, e.curve) = (group, true);
                }
            }
        }
        made
    }
    /// Turns the faces connected to this one so that they show the same side as it does.
    /// Returns how many were turned. Where more than two meet there is no telling.
    pub fn orient(&mut self, seed: u32) -> usize {
        let at = self.edge_faces();
        let runs = |f: &Face, a: u32, b: u32| f.loops.iter().any(|l| (0..l.len()).any(|i| (l[i], l[(i + 1) % l.len()]) == (a, b)));
        let (mut seen, mut todo, mut turned) = (HashSet::from([seed]), vec![seed], 0);
        while let Some(f) = todo.pop() {
            for e in self.edges_of_face(f) {
                let [x, y] = at[&e][..] else { continue };
                let other = if x == f { y } else { x };
                if !seen.insert(other) {
                    continue;
                }
                let (a, b) = self.edge(e).map(|e| (e.a, e.b)).unwrap_or_default();
                // Faces that show the same side go along their common edge in opposite directions.
                if let (Some(f), Some(g)) = (self.face(f), self.face(other))
                    && runs(f, a, b) == runs(g, a, b)
                {
                    self.reverse(other);
                    turned += 1;
                }
                todo.push(other);
            }
        }
        turned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    fn cube() -> Model {
        let mut m = Model::default();
        let p = [(0., 0.), (2., 0.), (2., 2.), (0., 2.)].map(|(x, y)| dvec3(x, y, 0.));
        m.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
        let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        m.push_pull(f, 2. * n).unwrap();
        m
    }

    #[test]
    fn divided_edges_belong_to_their_faces() {
        let mut m = cube();
        let e = m.edges().next().unwrap().0;
        m.divide(e, 5);
        assert_eq!((m.edges().count(), m.verts().count(), m.faces().count()), (16, 12, 6));
        assert!((m.volume().unwrap() - 8.).abs() < 1e-9);
        assert_eq!(m.faces().map(|f| f.1.loops[0].len()).sum::<usize>(), 24 + 8);
        let len = |m: &Model, e: &crate::model::Edge| m.v(e.a).distance(m.v(e.b));
        assert_eq!(m.edges().filter(|(_, e)| (len(&m, e) - 0.4).abs() < 1e-9).count(), 5);
        m.divide(99, 3);
        assert_eq!(m.edges().count(), 16);
    }

    #[test]
    fn strings_are_welded_and_taken_apart() {
        let mut m = Model::default();
        let p = |x: f64, y: f64| dvec3(x, y, 0.);
        // A zigzag, and a fork beside it.
        for (a, b) in [(p(0., 0.), p(1., 1.)), (p(1., 1.), p(2., 0.)), (p(2., 0.), p(3., 1.))] {
            m.draw(&[(a, b)], false);
        }
        for end in [p(5., 5.), p(6., 6.), p(7., 5.)] {
            m.draw(&[(p(6., 5.5), end)], false);
        }
        let all: HashSet<u32> = m.edges().map(|e| e.0).collect();
        assert_eq!(m.weld(&all), 1);
        let first = m.edges().find(|(_, e)| m.v(e.a).x < 1. || m.v(e.b).x < 1.).unwrap().0;
        assert_eq!(m.curve_of(first).len(), 3);
        assert_eq!(m.edges().filter(|e| e.1.group == 0 && !e.1.curve).count(), 3);
        m.explode_curves(&all);
        m.group_curves();
        assert_eq!(m.curve_of(first), [first]);
    }

    #[test]
    fn faces_follow_the_one_pointed_at() {
        let mut m = cube();
        let ids: Vec<u32> = m.faces().map(|f| f.0).collect();
        [ids[1], ids[3], ids[4]].into_iter().for_each(|f| m.reverse(f));
        assert_eq!(m.orient(ids[0]), 3);
        let out = |m: &Model| m.faces().all(|(_, f)| f.n.dot(m.v(f.loops[0][0]) - dvec3(1., 1., 1.)) > 0.);
        let inward = |m: &Model| m.faces().all(|(_, f)| f.n.dot(m.v(f.loops[0][0]) - dvec3(1., 1., 1.)) < 0.);
        assert!(out(&m) || inward(&m));
        m.reverse(ids[2]);
        assert_eq!(m.orient(ids[2]), 5);
        assert!(out(&m) || inward(&m));
        assert_eq!(m.orient(ids[2]), 0);
    }
}
