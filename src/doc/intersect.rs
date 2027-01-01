//! Intersect Faces: edges where the selection runs through something.

use super::{Doc, Look};
use crate::model::Model;
use crate::model::cross::{Sheet, meets};
use glam::DAffine3;
use std::collections::HashSet;

/// What the selected faces are intersected with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum With {
    /// Everything there is.
    Model,
    /// Only each other.
    Selection,
    /// What is in the group being edited, and the groups in it.
    Context,
}

/// Which pieces belong together and are not intersected with themselves.
#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Face(u32),
    Inst(usize),
    Outside,
}

impl Doc {
    /// Adds edges to the active model wherever the given faces, and those inside the given
    /// instances, meet others; faces of the active model are split by them. Hidden ones do
    /// not take part. Returns the new edges.
    pub fn intersect(&mut self, faces: &HashSet<u32>, insts: &HashSet<u32>, with: With) -> HashSet<u32> {
        let mut all: Vec<(Owner, Vec<Sheet>)> = vec![];
        for (i, f) in self.model.faces().filter(|(_, f)| f.hidden == 0 && self.tags.shows(f.tag)) {
            let mut s = vec![];
            Sheet::placed(&self.model, f, &DAffine3::IDENTITY, &mut s);
            all.push((Owner::Face(i), s));
        }
        let tags = self.tags.clone();
        let gather = |m: &Model, xf: DAffine3, out: &mut Vec<Sheet>| {
            m.faces().filter(|(_, f)| f.hidden == 0 && tags.shows(f.tag)).for_each(|(_, f)| Sheet::placed(m, f, &xf, out));
        };
        for (i, x) in self.insts.iter().enumerate() {
            let mut s = vec![];
            self.visit_looks(x.def, x.xf, Look::default().within(x, &self.tags), &mut |m, xf, look| {
                if !look.hidden && !look.off {
                    gather(m, xf, &mut s);
                }
            });
            all.push((Owner::Inst(i), s));
        }
        if with == With::Model {
            let (back, mut s) = (self.xf().inverse(), vec![]);
            self.visit_rest(&mut |m, xf, place, look| {
                if place == super::Place::Outside && !look.hidden && !look.off {
                    gather(m, back * xf, &mut s);
                }
            });
            all.push((Owner::Outside, s));
        }
        let chosen = |o: Owner| match o {
            Owner::Face(f) => faces.contains(&f),
            Owner::Inst(i) => insts.contains(&(i as u32)),
            Owner::Outside => false,
        };
        let (mut mine, mut of_mine, mut other, mut of_other) = (vec![], vec![], vec![], vec![]);
        for (o, s) in all {
            let n = s.len();
            if chosen(o) {
                mine.extend(s);
                of_mine.extend(std::iter::repeat_n(o, n));
            } else if with != With::Selection {
                other.extend(s);
                of_other.extend(std::iter::repeat_n(o, n));
            }
        }
        let mut segs = meets(&mine, &mine, |i, j| i >= j || of_mine[i] == of_mine[j]);
        segs.extend(meets(&mine, &other, |_, _| false));
        self.model.score(&segs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::EPS;
    use crate::material::{Paint, Uv};
    use glam::{DVec3, dvec3};

    fn block(at: DVec3, size: DVec3) -> Model {
        let mut m = Model::default();
        let p = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| at + dvec3(x * size.x, y * size.y, 0.));
        m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        m.push_pull(f, size.z * n).unwrap();
        m
    }
    fn every(m: &Model) -> (HashSet<u32>, HashSet<u32>) {
        (m.faces().map(|f| f.0).collect(), m.edges().map(|e| e.0).collect())
    }
    /// A 4 × 4 × 1 slab and a post standing through it, each in the scene or in a group.
    fn scene(slab: bool, post: bool) -> Doc {
        let mut d = Doc::default();
        for (m, grouped) in [
            (block(DVec3::ZERO, dvec3(4., 4., 1.)), slab),
            (block(dvec3(1., 1., -1.), dvec3(1., 1., 3.)), post),
        ] {
            if grouped {
                let mut g = Doc::from_model(m);
                let (f, e) = every(&g.model);
                g.make_group(&f, &e, &HashSet::new(), false, "G");
                d.defs.push(g.defs[1].clone());
                d.insts.push(super::super::Inst { def: d.defs.len() - 1, ..g.insts[0] });
            } else {
                // Side by side without touching: appending would cut them already.
                let n = d.model.verts().count() as u32;
                assert_eq!(n, 0);
                d.model = m;
            }
        }
        d
    }

    #[test]
    fn a_grouped_post_cuts_the_slab() {
        for with in [With::Model, With::Context] {
            let mut d = scene(false, true);
            let (f, _) = every(&d.model);
            let new = d.intersect(&f, &HashSet::new(), with);
            // A square above and one below; nothing is added to the group.
            assert_eq!((new.len(), d.model.faces().count()), (8, 8));
            assert!(d.model.volume().is_some_and(|v| (v - 16.).abs() < 1e-9));
            assert_eq!(d.defs[1].model.faces().count(), 6);
            // Once more changes nothing.
            let (f, _) = every(&d.model);
            assert!(d.intersect(&f, &HashSet::new(), with).is_empty());
            assert_eq!(d.model.faces().count(), 8);
        }
        // On its own the selection meets nothing.
        let mut d = scene(false, true);
        let (f, _) = every(&d.model);
        assert!(d.intersect(&f, &HashSet::new(), With::Selection).is_empty());
        assert_eq!(d.intersect(&f, &HashSet::from([0]), With::Selection).len(), 8);
        // One face alone is cut alone.
        let mut d = scene(false, true);
        let top = d.model.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
        assert_eq!(d.intersect(&HashSet::from([top]), &HashSet::new(), With::Model).len(), 4);
        // Hidden things do not count.
        let mut d = scene(false, true);
        d.insts[0].hidden = 1;
        assert!(d.intersect(&f, &HashSet::new(), With::Model).is_empty());
    }

    #[test]
    fn edges_go_into_the_open_group() {
        let mut d = scene(true, true);
        // Between two groups: loose edges around both, belonging to neither.
        let new = d.clone().intersect(&HashSet::new(), &HashSet::from([0, 1]), With::Selection);
        assert_eq!(new.len(), 8);
        // Inside one, stretched and turned, against what is outside.
        let t = DAffine3::from_rotation_z(0.3) * DAffine3::from_scale(dvec3(-2., 1., 0.5));
        assert!(d.transform_insts(&HashSet::from([0, 1]), &t));
        d.enter(0);
        let (f, _) = every(&d.model);
        assert!(d.clone().intersect(&f, &HashSet::new(), With::Context).is_empty());
        let new = d.intersect(&f, &HashSet::new(), With::Model);
        assert_eq!((new.len(), d.model.faces().count()), (8, 8));
        let holed = d.model.faces().filter(|(_, f)| f.loops.len() == 2).map(|(_, f)| d.model.area(f));
        let holed: Vec<f64> = holed.collect();
        assert!(holed.len() == 2 && holed.iter().all(|a| (a - 15.).abs() < EPS));
    }

    #[test]
    fn coplanar_and_crossing_faces_in_one_model() {
        // A wall pasted through a floor without being cut.
        let mut d = Doc::from_model(block(DVec3::ZERO, dvec3(4., 4., 1.)));
        let wall = block(dvec3(1., 0., 1.), dvec3(1., 4., 1.));
        let mut g = Doc::from_model(wall);
        let (f, e) = every(&g.model);
        g.make_group(&f, &e, &HashSet::new(), false, "G");
        d.defs.push(g.defs[1].clone());
        d.insts.push(g.insts[0]);
        // It stands on the top, whose edge it touches twice: two lines across.
        let (f, _) = every(&d.model);
        let new = d.intersect(&f, &HashSet::new(), With::Model);
        assert_eq!((new.len(), d.model.faces().count()), (2, 8));
        assert!(d.model.volume().is_some());
    }

    #[test]
    fn rounded_bodies_meet_in_a_closed_line() {
        let tube = |r: f64| {
            let mut m = Model::default();
            let at = |i: usize| (i as f64 / 24. * std::f64::consts::TAU).sin_cos();
            let p = |i: usize| dvec3(at(i).1 * r, at(i).0 * r, 0.);
            m.draw(&(0..24).map(|i| (p(i), p(i + 1))).collect::<Vec<_>>(), true);
            let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
            m.push_pull(f, 6. * n).unwrap();
            m
        };
        let mut d = Doc::from_model(tube(1.));
        let mut g = Doc::from_model(tube(0.6));
        let (f, e) = every(&g.model);
        g.make_group(&f, &e, &HashSet::new(), false, "G");
        d.defs.push(g.defs[1].clone());
        d.insts.push(g.insts[0]);
        let to = DAffine3::from_translation(dvec3(0.05, 0., 3.)) * DAffine3::from_rotation_y(1.2);
        let to = to * DAffine3::from_translation(dvec3(0., 0., -3.));
        d.transform_insts(&HashSet::from([0]), &to);
        let (f, _) = every(&d.model);
        let n = d.model.faces().count();
        let new = d.intersect(&f, &HashSet::new(), With::Model);
        assert!(d.model.volume().is_some(), "two closed lines, every new edge between two faces");
        assert!(new.len() > 40 && d.model.faces().count() >= n + 20);
    }

    #[test]
    fn pictures_run_on_over_the_new_edges() {
        let mut d = scene(false, true);
        let uv = Uv { u: [1., 0.2, 0.1, 0.3], v: [-0.2, 1., 0.4, 0.6], projected: false };
        let (faces, _) = every(&d.model);
        d.paint_faces(&faces, Some(Paint::of(1)), Some((0, uv)));
        let top = |d: &Doc| d.model.faces().filter(|f| f.1.n.z > 0.9).map(|f| d.model.uv_of(f.0, false)).collect::<Vec<_>>();
        let before = top(&d);
        assert_eq!(before.len(), 1);
        d.intersect(&faces, &HashSet::new(), With::Model);
        assert_eq!(top(&d), [before[0]; 2]);
    }
}
