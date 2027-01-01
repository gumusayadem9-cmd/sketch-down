//! Painting faces with pictures: where the picture lies on each.

use super::Model;
use crate::material::{Paint, Uv};
#[cfg(test)]
use glam::DVec3;
use std::collections::{HashMap, HashSet, VecDeque};

impl Model {
    /// Where the picture on a face lies, whether or not it was placed.
    pub fn uv_of(&self, f: u32) -> Option<Uv> {
        let f = self.face(f)?;
        let c = f.color?;
        c.id()?;
        Some(c.uv().map_or_else(|| Uv::aligned(f.n), |uv| uv.on(f.n)))
    }

    /// Paints faces with a picture. It runs on without a break over the edges of smooth
    /// surfaces and, when painting on from the face `from`, over the edges around that one.
    pub fn paper(&mut self, faces: &HashSet<u32>, paint: Paint, from: Option<(u32, Uv)>) {
        let ef = self.edge_faces();
        let from = from.filter(|(f, _)| self.face(*f).is_some());
        let mut done: HashMap<u32, Uv> = HashMap::new();
        let mut todo = VecDeque::new();
        if let Some((f, uv)) = from {
            if uv.projected {
                for &g in faces {
                    self.paint(g, Some(paint.placed(uv)));
                }
                return;
            }
            todo.push_back((f, uv));
        }
        let mut rest: Vec<u32> = faces.iter().copied().filter(|&f| self.face(f).is_some()).collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        loop {
            while let Some((f, uv)) = todo.pop_front() {
                let n = self.face(f).unwrap().n;
                for e in self.edges_of_face(f) {
                    let edge = *self.edge(e).unwrap();
                    for &g in &ef[&e] {
                        if g == f || !faces.contains(&g) || done.contains_key(&g) || (from.is_none() && !edge.soft) {
                            continue;
                        }
                        let (o, d) = (self.v(edge.a), self.v(edge.b) - self.v(edge.a));
                        // A neighbour turned inside out is bent as if it were not.
                        let to = self.face(g).unwrap().n * if self.same_way(f, g, edge.a, edge.b) { -1.0 } else { 1.0 };
                        let uv = uv.bent(o, d, n, to);
                        done.insert(g, uv);
                        todo.push_back((g, uv));
                    }
                }
            }
            let Some(f) = rest.pop() else { break };
            if done.contains_key(&f) {
                continue;
            }
            let n = self.face(f).unwrap().n;
            let uv = from.map_or_else(|| Uv::aligned(n), |(g, uv)| uv.transferred(self.face(g).unwrap().n, n).on(n));
            done.insert(f, uv);
            todo.push_back((f, uv));
        }
        for (f, uv) in done {
            self.paint(f, Some(paint.placed(uv)));
        }
    }
    /// Whether the contours of both faces run along an edge in the same direction.
    fn same_way(&self, f: u32, g: u32, a: u32, b: u32) -> bool {
        let forward = |f: u32| {
            let mut pairs = self.face(f).into_iter().flat_map(|f| &f.loops).flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])));
            pairs.any(|p| p == (a, b))
        };
        forward(f) == forward(g)
    }
    /// Keeps the pictures chosen by `which` where they are now, whatever happens to the axes.
    pub fn pin(&mut self, which: impl Fn(Paint) -> bool) {
        for f in self.faces.iter_mut().flatten() {
            f.color = f.color.map(|c| if c.uv().is_none() && which(c) { c.placed(Uv::aligned(f.n)) } else { c });
        }
    }
    /// Changes every paint; returns whether there was anything to change.
    pub fn repaint(&mut self, f: impl Fn(Paint) -> Option<Paint>) -> bool {
        let mut any = false;
        for face in self.faces.iter_mut().flatten() {
            let Some(old) = face.color else { continue };
            face.color = f(old);
            any |= face.color != Some(old);
        }
        any
    }
    /// Distance from the picture on one face to that on another along their common edge, for tests.
    #[cfg(test)]
    fn seam(&self, f: u32, g: u32) -> f64 {
        let shared = self.edges_of_face(f).into_iter().find(|e| self.edges_of_face(g).contains(e)).unwrap();
        let (a, b) = (self.v(self.edge(shared).unwrap().a), self.v(self.edge(shared).unwrap().b));
        let (x, y) = (self.uv_of(f).unwrap(), self.uv_of(g).unwrap());
        let off = |p: DVec3| x.at(p).distance(y.at(p));
        off(a).max(off(b))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{p, rect, ring};
    use super::*;
    use glam::{DAffine3, DQuat, dvec3};

    fn with_normal(m: &Model, n: DVec3) -> u32 {
        m.faces().find(|f| f.1.n.dot(n) > 0.999).unwrap().0
    }

    #[test]
    fn pictures_run_round_corners_and_cylinders() {
        let paint = Paint::of(7);
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 3., 0.);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 1.0);
        let all: HashSet<u32> = m.faces().map(|f| f.0).collect();
        let (front, right, top) = (with_normal(&m, -DVec3::Y), with_normal(&m, DVec3::X), with_normal(&m, DVec3::Z));
        // By itself every face is level and upright.
        m.paper(&all, paint, None);
        assert_eq!(m.uv_of(right), Some(Uv::aligned(DVec3::X)));
        // Painting on from the front, turned by a little, bends round the corners.
        let turned = Uv::aligned(-DVec3::Y).moved(&DAffine3::from_rotation_y(0.3)).unwrap();
        m.paper(&HashSet::from([front]), paint, Some((front, turned)));
        m.paint(front, Some(paint.placed(turned)));
        m.paper(&HashSet::from([right, top]), paint, Some((front, turned)));
        assert!(m.seam(front, right) < 1e-9 && m.seam(front, top) < 1e-9);
        // One of them turned inside out makes no difference.
        m.reverse(right);
        m.paper(&HashSet::from([right]), paint, Some((front, turned)));
        assert!(m.seam(front, right) < 1e-9);
        // Projected, both show the same function of the position.
        let flat = Uv { projected: true, ..turned };
        m.paper(&HashSet::from([top]), paint, Some((front, flat)));
        assert_eq!(m.face(top).unwrap().color, Some(paint.placed(flat)));

        // A whole cylinder has one seam at most.
        let mut c = Model::default();
        let pts: Vec<DVec3> = (0..12).map(|i| DQuat::from_rotation_z(i as f64 * std::f64::consts::TAU / 12.) * DVec3::X).collect();
        ring(&mut c, &pts, true);
        let f = c.faces().next().unwrap().0;
        c.push_pull(f, 2.0);
        let sides: Vec<u32> = c.faces().filter(|f| f.1.n.z.abs() < 0.1).map(|f| f.0).collect();
        c.paper(&sides.iter().copied().collect(), paint, None);
        let ef = c.edge_faces();
        let joins: Vec<_> = ef.values().filter(|f| f.iter().all(|f| sides.contains(f))).collect();
        assert_eq!(joins.len(), 12);
        assert!(joins.iter().filter(|f| c.seam(f[0], f[1]) > 1e-9).count() <= 1);
    }

    #[test]
    fn pictures_move_along() {
        let paint = Paint::of(7);
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 3., 0.);
        let f = m.faces().next().unwrap().0;
        m.paper(&HashSet::from([f]), paint, None);
        let at = m.uv_of(f).unwrap().at(p(2., 3., 0.));
        let all: HashSet<u32> = m.verts().map(|v| v.0).collect();
        let by = DAffine3::from_rotation_translation(DQuat::from_rotation_y(1.0), dvec3(5., 1., 2.));
        m.transform(&all, &by);
        let f = m.faces().next().unwrap().0;
        let uv = m.uv_of(f).unwrap();
        assert!(uv.at(by.transform_point3(p(2., 3., 0.))).distance(at) < 1e-9);
        // Pulling the face up adds walls, on which its picture would smear: they get an upright one.
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 3., 0.);
        let f = m.faces().next().unwrap().0;
        m.paper(&HashSet::from([f]), paint, None);
        m.push_pull(f, 1.0);
        let wall = with_normal(&m, DVec3::X);
        assert_eq!(m.uv_of(wall), Some(Uv::aligned(DVec3::X)));
        assert!(m.volume().is_some());
    }
}
