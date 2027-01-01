//! Painting faces with pictures: where the picture lies on each.

use super::{Edge, Model};
use crate::material::{Paint, Uv};
#[cfg(test)]
use glam::DVec3;
use std::collections::{HashMap, HashSet, VecDeque};

impl Model {
    /// Where the picture on one side of a face lies, whether or not it was placed.
    pub fn uv_of(&self, f: u32, back: bool) -> Option<Uv> {
        let f = self.face(f)?;
        f.color.uv(back, f.n)
    }
    /// The sides of `faces` that belong to one side of a surface: of those connected to `from`
    /// the ones on the same side of the surface as `back` is, of the others that one itself.
    pub fn facing(&self, faces: &HashSet<u32>, from: u32, back: bool) -> HashMap<u32, bool> {
        let ef = self.edge_faces();
        let (mut out, mut todo) = (HashMap::from([(from, back)]), vec![from]);
        while let Some(f) = todo.pop() {
            for e in self.edges_of_face(f) {
                let Edge { a, b, .. } = *self.edge(e).unwrap();
                for &g in &ef[&e] {
                    if faces.contains(&g) && !out.contains_key(&g) {
                        out.insert(g, out[&f] ^ self.same_way(f, g, a, b));
                        todo.push(g);
                    }
                }
            }
        }
        faces.iter().for_each(|f| _ = out.entry(*f).or_insert(back));
        out.retain(|f, _| faces.contains(f));
        out
    }

    /// Paints faces with a picture. It runs on without a break over the edges of smooth
    /// surfaces and, when painting on from the face `from`, over the edges around that one.
    /// For each face it is said whether its back is meant.
    pub fn paper(&mut self, faces: &HashMap<u32, bool>, paint: Paint, from: Option<(u32, Uv)>) {
        let ef = self.edge_faces();
        let from = from.filter(|(f, _)| self.face(*f).is_some());
        let mut done: HashMap<u32, Uv> = HashMap::new();
        let mut todo = VecDeque::new();
        if let Some((f, uv)) = from {
            if uv.projected {
                for (&g, &back) in faces {
                    self.paint_side(g, back, Some(paint.placed(uv)));
                }
                return;
            }
            todo.push_back((f, uv));
        }
        let mut rest: Vec<u32> = faces.keys().copied().filter(|&f| self.face(f).is_some()).collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        loop {
            while let Some((f, uv)) = todo.pop_front() {
                let n = self.face(f).unwrap().n;
                for e in self.edges_of_face(f) {
                    let edge = *self.edge(e).unwrap();
                    for &g in &ef[&e] {
                        if g == f || !faces.contains_key(&g) || done.contains_key(&g) || (from.is_none() && !edge.soft) {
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
            let uv = from.map_or_else(|| Uv::aligned(if faces[&f] { -n } else { n }), |(g, uv)| uv.transferred(self.face(g).unwrap().n, n).on(n));
            done.insert(f, uv);
            todo.push_back((f, uv));
        }
        for (f, uv) in done {
            self.paint_side(f, faces[&f], Some(paint.placed(uv)));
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
        let loose = |c: Paint| c.uv().is_none() && which(c);
        self.faces.change(
            |_, f| f.color.any().any(loose),
            |_, f| f.color = f.color.map(|c| Some(if loose(c) { c.placed(Uv::aligned(f.n)) } else { c })),
        );
    }
    /// Changes every paint; returns whether there was anything to change.
    pub fn repaint(&mut self, f: impl Fn(Paint) -> Option<Paint>) -> bool {
        let before = self.faces.stamp();
        self.faces.change(|_, x| x.color.any().any(|c| f(c) != Some(c)), |_, x| x.color = x.color.map(&f));
        before != self.faces.stamp()
    }
    /// Distance from the picture on one face to that on another along their common edge, for tests.
    #[cfg(test)]
    fn seam(&self, f: u32, g: u32) -> f64 {
        let shared = self.edges_of_face(f).into_iter().find(|e| self.edges_of_face(g).contains(e)).unwrap();
        let (a, b) = (self.v(self.edge(shared).unwrap().a), self.v(self.edge(shared).unwrap().b));
        let (x, y) = (self.uv_of(f, false).unwrap(), self.uv_of(g, false).unwrap());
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

    fn fronts(f: impl IntoIterator<Item = u32>) -> HashMap<u32, bool> {
        f.into_iter().map(|f| (f, false)).collect()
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
        m.paper(&fronts(all), paint, None);
        assert_eq!(m.uv_of(right, false), Some(Uv::aligned(DVec3::X)));
        // Painting on from the front, turned by a little, bends round the corners.
        let turned = Uv::aligned(-DVec3::Y).moved(&DAffine3::from_rotation_y(0.3)).unwrap();
        m.paper(&fronts([front]), paint, Some((front, turned)));
        m.paint(front, Some(paint.placed(turned)));
        m.paper(&fronts([right, top]), paint, Some((front, turned)));
        assert!(m.seam(front, right) < 1e-9 && m.seam(front, top) < 1e-9);
        // One of them turned inside out makes no difference.
        m.reverse(right);
        m.paper(&fronts([right]), paint, Some((front, turned)));
        assert!(m.seam(front, right) < 1e-9);
        // Projected, both show the same function of the position.
        let flat = Uv { projected: true, ..turned };
        m.paper(&fronts([top]), paint, Some((front, flat)));
        assert_eq!(m.face(top).unwrap().color.front, Some(paint.placed(flat)));

        // A whole cylinder has one seam at most.
        let mut c = Model::default();
        let pts: Vec<DVec3> = (0..12).map(|i| DQuat::from_rotation_z(i as f64 * std::f64::consts::TAU / 12.) * DVec3::X).collect();
        ring(&mut c, &pts, true);
        let f = c.faces().next().unwrap().0;
        c.push_pull(f, 2.0);
        let sides: Vec<u32> = c.faces().filter(|f| f.1.n.z.abs() < 0.1).map(|f| f.0).collect();
        c.paper(&fronts(sides.iter().copied()), paint, None);
        let ef = c.edge_faces();
        let joins: Vec<_> = ef.iter().map(|x| x.1).filter(|f| f.iter().all(|f| sides.contains(f))).collect();
        assert_eq!(joins.len(), 12);
        assert!(joins.iter().filter(|f| c.seam(f[0], f[1]) > 1e-9).count() <= 1);
    }

    #[test]
    fn pictures_move_along() {
        let paint = Paint::of(7);
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 3., 0.);
        let f = m.faces().next().unwrap().0;
        m.paper(&fronts([f]), paint, None);
        let at = m.uv_of(f, false).unwrap().at(p(2., 3., 0.));
        let all: HashSet<u32> = m.verts().map(|v| v.0).collect();
        let by = DAffine3::from_rotation_translation(DQuat::from_rotation_y(1.0), dvec3(5., 1., 2.));
        m.transform(&all, &by);
        let f = m.faces().next().unwrap().0;
        let uv = m.uv_of(f, false).unwrap();
        assert!(uv.at(by.transform_point3(p(2., 3., 0.))).distance(at) < 1e-9);
        // Pulling the face up adds walls, on which its picture would smear: they get an upright one.
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 3., 0.);
        let f = m.faces().next().unwrap().0;
        m.paper(&fronts([f]), paint, None);
        m.push_pull(f, 1.0);
        let wall = with_normal(&m, DVec3::X);
        assert_eq!(m.uv_of(wall, false), Some(Uv::aligned(DVec3::X)));
        assert!(m.volume().is_some());
    }
}
