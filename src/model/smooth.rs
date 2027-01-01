//! Shading over soft edges: the corners that meet at a point of a smooth surface share one normal.

use super::{Edge, Model};
use glam::DVec3;
use std::collections::HashMap;

/// Corners joined into fans, each knowing whether its face looks the same way as its fan's first.
#[derive(Default)]
struct Fans {
    up: Vec<u32>,
    turned: Vec<bool>,
}

impl Fans {
    fn add(&mut self) -> u32 {
        self.up.push(self.up.len() as u32);
        self.turned.push(false);
        self.up.len() as u32 - 1
    }
    fn root(&mut self, mut i: u32) -> (u32, bool) {
        let mut turned = false;
        while self.up[i as usize] != i {
            let (p, above) = (self.up[i as usize], self.up[self.up[i as usize] as usize]);
            // Skips one on the way, for the next time.
            if above != p {
                self.turned[i as usize] ^= self.turned[p as usize];
                self.up[i as usize] = above;
            }
            turned ^= self.turned[i as usize];
            i = self.up[i as usize];
        }
        (i, turned)
    }
    fn join(&mut self, i: u32, j: u32, turned: bool) {
        let ((i, a), (j, b)) = (self.root(i), self.root(j));
        if i != j {
            self.up[j as usize] = i;
            self.turned[j as usize] = a ^ b ^ turned;
        }
    }
}

impl Model {
    /// Normals at the corners beside soft edges, by face and vertex; the others have that of
    /// their face. `sides` tells the faces beside an edge and whether their contours run
    /// the way it does, `normal` how a face's normal appears where the model is placed.
    pub fn smooth_normals<I: Iterator<Item = (u32, bool)>>(&self, sides: impl Fn(u32, &Edge) -> I, normal: impl Fn(DVec3) -> DVec3) -> HashMap<(u32, u32), DVec3> {
        let mut at: HashMap<(u32, u32), u32> = HashMap::new();
        let mut fans = Fans::default();
        let mut faces = vec![];
        for (i, e) in self.edges().filter(|(_, e)| e.soft) {
            let mut fs = sides(i, e);
            let (Some((f, x)), Some((g, y)), None) = (fs.next(), fs.next(), fs.next()) else { continue };
            for v in [e.a, e.b] {
                let [i, j] = [f, g].map(|f| *at.entry((f, v)).or_insert_with(|| fans.add()));
                // Neighbours looking the same way run along their edge in opposite directions.
                fans.join(i, j, x == y);
            }
            faces.extend([f, g]);
        }
        faces.sort_unstable();
        faces.dedup();
        let mut sums = vec![DVec3::ZERO; fans.up.len()];
        for &f in &faces {
            let Some(face) = self.face(f) else { continue };
            let n = normal(face.n);
            for l in &face.loops {
                for k in 0..l.len() {
                    let Some(&i) = at.get(&(f, l[k])) else { continue };
                    let [a, v, b] = [l[(k + l.len() - 1) % l.len()], l[k], l[(k + 1) % l.len()]].map(|v| self.v(v));
                    // By angle, so that it does not matter into how many faces a side is divided.
                    let (root, turned) = fans.root(i);
                    sums[root as usize] += n * (a - v).angle_between(b - v) * if turned { -1.0 } else { 1.0 };
                }
            }
        }
        let on = |f: u32| self.face(f).map_or(DVec3::Z, |f| normal(f.n));
        let corner = |((f, v), i): ((u32, u32), u32)| {
            let (root, turned) = fans.root(i);
            let (flat, n) = (on(f), sums[root as usize].normalize_or_zero() * if turned { -1.0 } else { 1.0 });
            // At a fold no normal suits both sides.
            ((f, v), if n.dot(flat) > 1e-3 { n } else { flat })
        };
        at.into_iter().map(corner).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::export::smooth_normals;
    use crate::model::Model;
    use crate::model::tests::rect;
    use glam::DVec3;

    /// A box whose edges are all soft.
    fn pillow() -> Model {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 2., 2., 0.);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0);
        let all: Vec<u32> = m.edges().map(|e| e.0).collect();
        m.soften(all, true);
        m
    }

    #[test]
    fn a_soft_box_shades_evenly() {
        let mut m = pillow();
        let radial = |m: &Model, v: u32| (m.v(v) - DVec3::ONE).normalize();
        let all = smooth_normals(&m);
        assert_eq!(all.len(), 24);
        assert!(all.iter().all(|((_, v), n)| n.distance(radial(&m, *v)) < 1e-9), "{all:?}");
        // A face turned the wrong way has the opposite normal, and its neighbours do not mind.
        let f = m.faces().next().unwrap().0;
        m.reverse(f);
        let all = smooth_normals(&m);
        assert!(all.iter().all(|((g, v), n)| n.distance(radial(&m, *v) * if *g == f { -1.0 } else { 1.0 }) < 1e-9), "{all:?}");
    }

    #[test]
    fn hard_edges_part_the_shading() {
        let mut m = pillow();
        let top: Vec<u32> = m.edges().filter(|(_, e)| m.v(e.a).z + m.v(e.b).z > 3.9).map(|e| e.0).collect();
        m.soften(top, false);
        // A face divided in two counts no more than before.
        m.draw(&[(DVec3::new(0., 0., 0.), DVec3::new(2., 0., 2.))], false);
        let all = smooth_normals(&m);
        for ((f, v), n) in all {
            if m.v(v).z > 1.9 {
                assert!(n.z.abs() < 1e-9 && m.face(f).unwrap().n.dot(n) > 0.4, "{n}");
            } else {
                assert!((n.z + 1.0 / 3f64.sqrt()).abs() < 1e-9, "{n}");
            }
        }
    }
}
