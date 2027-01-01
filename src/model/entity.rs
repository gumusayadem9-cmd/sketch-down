//! What the user sees as one entity: a curve made of many segments, a smooth surface
//! made of many faces. Also hiding and softening, which decide what is seen at all.

use super::{Edge, Model};
use crate::material::Paint;
use std::collections::{HashMap, HashSet};

impl Model {
    // ---- curves -----------------------------------------------------------

    /// A number no curve uses yet.
    pub(super) fn next_group(&self) -> u32 {
        self.edges().map(|(_, e)| e.group).max().unwrap_or(0) + 1
    }
    /// Runs something that adds edges, which join curve `group` unless that is 0.
    pub(super) fn with_pen<R>(&mut self, group: u32, f: impl FnOnce(&mut Self) -> R) -> R {
        let old = std::mem::replace(&mut self.pen, group);
        let r = f(self);
        self.pen = old;
        r
    }
    /// Numbers the curves `first`, `first + 1`, … and collects unnumbered segments, as
    /// older files have them, into curves.
    pub(super) fn renumber_curves(&mut self, first: u32) {
        let mut new: HashMap<u32, u32> = HashMap::new();
        self.edges.change(
            |_, e| e.group > 0,
            |_, e| {
                let next = first + new.len() as u32;
                e.group = *new.entry(e.group).or_insert(next);
            },
        );
        self.group_from(first + new.len() as u32);
    }
    /// Makes curves of segments marked as such without saying which curve they belong to.
    pub fn group_curves(&mut self) {
        if self.edges().any(|(_, e)| e.curve && e.group == 0) {
            self.group_from(self.next_group());
        }
    }
    fn group_from(&mut self, mut next: u32) {
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, e) in self.edges().filter(|(_, e)| e.curve && e.group == 0) {
            at.entry(e.a).or_default().push(i);
            at.entry(e.b).or_default().push(i);
        }
        for i in 0..self.edges.len() as u32 {
            let mut todo = vec![i];
            let mut found = false;
            while let Some(i) = todo.pop() {
                if !self.edge(i).is_some_and(|e| e.curve && e.group == 0) {
                    continue;
                }
                let Some(e) = self.edges.get_mut(i as usize) else { continue };
                e.group = next;
                found = true;
                // Where three or more meet, curves only touch.
                todo.extend([e.a, e.b].iter().map(|v| &at[v]).filter(|l| l.len() == 2).flatten());
            }
            next += found as u32;
        }
    }
    /// The edge together with the rest of its curve.
    pub fn curve_of(&self, id: u32) -> Vec<u32> {
        match self.edge(id) {
            Some(e) if e.group > 0 => self.edges().filter(|(_, x)| x.group == e.group).map(|x| x.0).collect(),
            Some(_) => vec![id],
            None => vec![],
        }
    }

    // ---- surfaces ------------------------------------------------------------

    /// Faces joined by soft edges, one list per surface. Faces on their own are left out.
    pub fn surfaces(&self) -> Vec<Vec<u32>> {
        if !self.edges().any(|(_, e)| e.soft) {
            return vec![];
        }
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for (e, fs) in self.edge_faces().iter() {
            if self.edge(e).is_some_and(|e| e.soft) && fs.len() > 1 {
                for w in fs.windows(2) {
                    next.entry(w[0]).or_default().push(w[1]);
                    next.entry(w[1]).or_default().push(w[0]);
                }
            }
        }
        let mut seen = HashSet::new();
        let mut all = vec![];
        for &f in next.keys() {
            let (mut todo, mut one) = (vec![f], vec![]);
            while let Some(f) = todo.pop() {
                if seen.insert(f) {
                    one.push(f);
                    todo.extend(&next[&f]);
                }
            }
            if !one.is_empty() {
                all.push(one);
            }
        }
        all
    }
    /// Soft edges between two of the given faces.
    pub fn seams(&self, faces: &HashSet<u32>) -> Vec<u32> {
        let mut n: HashMap<u32, u32> = HashMap::new();
        for e in faces.iter().flat_map(|&f| self.edges_of_face(f)) {
            *n.entry(e).or_default() += 1;
        }
        n.into_iter().filter(|x| x.1 > 1 && self.edge(x.0).is_some_and(|e| e.soft)).map(|x| x.0).collect()
    }
    /// Faces with one colour on a side that can be reached from `f` without leaving that colour.
    pub fn same_colour_around(&self, f: u32, back: bool) -> HashSet<u32> {
        let Some(c) = self.face(f).map(|f| f.color.on(back).map(Paint::bare)) else { return HashSet::new() };
        let ef = self.edge_faces();
        let (mut seen, mut todo) = (HashSet::from([f]), vec![f]);
        while let Some(f) = todo.pop() {
            for g in self.edges_of_face(f).iter().flat_map(|e| &ef[e]) {
                if self.face(*g).is_some_and(|g| g.color.on(back).map(Paint::bare) == c) && seen.insert(*g) {
                    todo.push(*g);
                }
            }
        }
        seen
    }

    /// With a colour for the faces that have none.
    pub fn with_base_colour(&self, c: Paint) -> Self {
        let mut m = self.clone();
        m.faces.change(|_, f| f.color.front.is_none() || f.color.back.is_none(), |_, f| f.color = f.color.or(Some(c)));
        m
    }

    // ---- visibility -------------------------------------------------------------

    pub fn last_hidden(&self) -> u32 {
        let e = self.edges().map(|(_, e)| e.hidden).max();
        e.max(self.faces().map(|(_, f)| f.hidden).max()).unwrap_or(0)
    }
    /// `stamp` 0 shows them again.
    pub fn hide_edges(&mut self, ids: impl IntoIterator<Item = u32>, stamp: u32) {
        self.each_edge(ids, |e| e.hidden = stamp);
    }
    pub fn hide_faces(&mut self, ids: impl IntoIterator<Item = u32>, stamp: u32) {
        for i in ids {
            if let Some(f) = self.faces.get_mut(i as usize) {
                f.hidden = stamp;
            }
        }
    }
    /// Shows everything hidden at `stamp` or later.
    pub fn unhide_since(&mut self, stamp: u32) {
        self.edges.change(|_, e| e.hidden > 0 && e.hidden >= stamp, |_, e| e.hidden = 0);
        self.faces.change(|_, f| f.hidden > 0 && f.hidden >= stamp, |_, f| f.hidden = 0);
    }
    /// Soft edges are not drawn, and blend the shading of the faces they join into a surface.
    pub fn soften(&mut self, ids: impl IntoIterator<Item = u32>, soft: bool) {
        self.each_edge(ids, |e| e.soft = soft);
    }
    fn each_edge(&mut self, ids: impl IntoIterator<Item = u32>, f: impl Fn(&mut Edge)) {
        for i in ids {
            if let Some(e) = self.edges.get_mut(i as usize) {
                f(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::EPS;
    use glam::{DAffine3, DVec3, dvec3};

    fn ring(c: DVec3, r: f64, n: usize) -> Vec<(DVec3, DVec3)> {
        let at = |i: usize| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            c + dvec3(a.cos(), a.sin(), 0.) * r
        };
        (0..n).map(|i| (at(i), at((i + 1) % n))).collect()
    }
    /// Sizes of the curves, ascending.
    fn curves(m: &Model) -> Vec<usize> {
        let mut n: HashMap<u32, usize> = HashMap::new();
        for (_, e) in m.edges().filter(|(_, e)| e.curve) {
            assert!(e.group > 0, "segment without a curve");
            *n.entry(e.group).or_default() += 1;
        }
        let mut v: Vec<usize> = n.into_values().collect();
        v.sort_unstable();
        v
    }
    fn cylinder() -> Model {
        let mut m = Model::default();
        m.draw(&ring(DVec3::ZERO, 1.0, 24), true);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0).unwrap();
        m
    }

    #[test]
    fn a_drawn_curve_is_one_and_extruding_makes_another() {
        let mut m = cylinder();
        assert_eq!(curves(&m), [24, 24]);
        let e = m.edges().find(|(_, e)| e.curve).unwrap().0;
        assert_eq!(m.curve_of(e).len(), 24);
        let sides = m.surfaces();
        assert_eq!((sides.len(), sides[0].len()), (1, 24));
        assert_eq!(m.seams(&sides[0].iter().copied().collect()).len(), 24);
        // Again and again, without the numbers running away.
        for _ in 0..50 {
            let top = m.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
            m.push_pull(top, 0.1).unwrap();
        }
        assert_eq!(curves(&m), [24, 24]);
        assert!(m.next_group() < 200);
        assert!((m.bounds().unwrap().1.z - 7.0).abs() < 1e-6);
    }

    #[test]
    fn curves_survive_splits_copies_and_transforms() {
        let mut m = Model::default();
        m.draw(&ring(DVec3::ZERO, 1.0, 12), true);
        // Through two corners and, turned a little, through two segments.
        m.draw(&[(dvec3(-2., 0., 0.), dvec3(2., 0., 0.))], false);
        m.draw(&[(dvec3(-2., -0.3, 0.), dvec3(2., 0.3, 0.))], false);
        assert_eq!(curves(&m), [14]);
        let whole = m.clone();
        for by in [dvec3(9., 0., 0.), dvec3(0.5, 0., 0.)] {
            let mut m = whole.clone();
            m.append(&whole, &DAffine3::from_translation(by));
            assert_eq!(curves(&m).len(), 2, "copies are curves of their own");
            assert!(curves(&m).iter().all(|n| *n >= 14));
        }
        let all: HashSet<u32> = m.verts().map(|v| v.0).collect();
        m.transform(&all, &DAffine3::from_scale(dvec3(-2., 1., 1.)));
        assert_eq!(curves(&m), [14]);
        let edges = m.edges().map(|x| x.0).collect();
        assert_eq!(curves(&m.detach(&HashSet::new(), &edges)), [14]);
    }

    #[test]
    fn welding_keeps_the_curve() {
        let mut m = Model::default();
        m.draw(&ring(DVec3::ZERO, 1.0, 12), true);
        let v = m.verts().map(|v| v.0).take(2).collect::<Vec<_>>();
        let by = m.v(v[1]) - m.v(v[0]);
        m.translate(&HashSet::from([v[0]]), by);
        assert_eq!(curves(&m), [11]);
    }

    #[test]
    fn unnumbered_segments_are_grouped_when_loaded() {
        let mut m = cylinder();
        m.draw(&ring(dvec3(5., 0., 0.), 1.0, 8), true);
        // Touches the last one in a corner.
        m.draw(&ring(dvec3(7., 0., 0.), 1.0, 8), true);
        assert_eq!(curves(&m), [8, 8, 24, 24]);
        let s = serde_json::to_string(&m).unwrap();
        assert_eq!(curves(&Model::from_json(&s).unwrap()), [8, 8, 24, 24]);
        let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
        for e in v["edges"].as_array_mut().unwrap() {
            if let Some(e) = e.as_object_mut() {
                e.remove("group");
            }
        }
        assert_eq!(curves(&Model::from_json(&v.to_string()).unwrap()), [8, 8, 24, 24]);
        // A hostile number must not overflow.
        let s = s.replace("\"group\":1", "\"group\":4294967295");
        let mut m = Model::from_json(&s).unwrap();
        m.draw(&ring(dvec3(50., 0., 0.), 1.0, 8), true);
        assert!(m.next_group() < 10);
    }

    #[test]
    fn hidden_things_stay_hidden_through_edits() {
        let mut m = Model::default();
        let p = [dvec3(0., 0., 0.), dvec3(4., 0., 0.), dvec3(4., 4., 0.), dvec3(0., 4., 0.)];
        m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        m.hide_faces([0], 1);
        m.hide_edges([0], 2);
        assert_eq!(m.last_hidden(), 2);
        // Splitting both keeps all pieces hidden, the new line is not.
        m.draw(&[(dvec3(2., 0., 0.), dvec3(2., 4., 0.))], false);
        assert_eq!(m.faces().filter(|(_, f)| f.hidden == 1).count(), 2);
        assert_eq!(m.edges().filter(|(_, e)| e.hidden == 2).count(), 2);
        assert!(m.edges().filter(|(_, e)| (m.v(e.a).x - 2.).abs() + (m.v(e.b).x - 2.).abs() < EPS).all(|(_, e)| e.visible()));
        let again = Model::from_json(&serde_json::to_string(&m).unwrap()).unwrap();
        for by in [0.0, 1.0, 9.0] {
            // Joined with something, or standing apart.
            let mut n = Model::default();
            n.draw(&[(p[0], p[2]), (p[2], p[3]), (p[3], p[0])], false);
            n.append(&again, &DAffine3::from_translation(DVec3::Z * by));
            assert!(n.faces().filter(|(_, f)| f.hidden == 1).count() >= 2, "{by}");
            assert!(n.edges().filter(|(_, e)| e.hidden == 2).count() >= 2, "{by}");
        }
        m.unhide_since(2);
        assert_eq!(m.last_hidden(), 1);
        m.unhide_since(1);
        assert_eq!(m.last_hidden(), 0);
    }

    #[test]
    fn softening_joins_faces() {
        let mut m = cylinder();
        let lid: Vec<u32> = m.edges().filter(|(_, e)| !e.soft && m.v(e.a).z > 1.0).map(|x| x.0).collect();
        m.soften(lid.clone(), true);
        assert_eq!(m.surfaces()[0].len(), 25);
        m.soften(lid, false);
        assert_eq!(m.surfaces()[0].len(), 24);
    }

    #[test]
    fn colour_spreads_to_its_border() {
        let mut m = cylinder();
        let side = m.surfaces().remove(0);
        let red = Some([255, 0, 0].into());
        side.iter().take(24).for_each(|&f| m.paint(f, red));
        assert_eq!(m.same_colour_around(side[0], false).len(), 24);
        let top = m.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
        assert_eq!(m.same_colour_around(top, false), HashSet::from([top]));
    }

    #[test]
    fn a_polygon_is_one_entity_with_sharp_corners() {
        let mut m = Model::default();
        m.draw_polygon(&ring(DVec3::ZERO, 1.0, 6));
        let one = m.edges().next().unwrap().0;
        assert_eq!(m.curve_of(one).len(), 6);
        // A curve of its own, next to it, does not join.
        m.draw(&ring(dvec3(5., 0., 0.), 1.0, 8), true);
        let f = m.edge_faces()[&one][0];
        m.push_pull(f, 2.0).unwrap();
        assert!(m.surfaces().is_empty());
        let m = Model::from_json(&serde_json::to_string(&m).unwrap()).unwrap();
        let groups = |m: &Model| {
            let mut n: HashMap<u32, usize> = HashMap::new();
            m.edges().filter(|(_, e)| e.group > 0).for_each(|(_, e)| *n.entry(e.group).or_default() += 1);
            let mut v: Vec<usize> = n.into_values().collect();
            v.sort_unstable();
            v
        };
        assert_eq!(groups(&m), [6, 6, 8]);
        // Standing apart, and joined to what is there.
        for by in [20.0, 1.0] {
            let mut n = m.clone();
            n.append(&m, &DAffine3::from_translation(dvec3(0., by, 0.)));
            assert!(groups(&n).len() == 6, "{by}: {:?}", groups(&n));
        }
        assert_eq!(m.edges().filter(|(_, e)| !e.curve && e.group == 0 && !e.soft).count(), 6);
    }
}
