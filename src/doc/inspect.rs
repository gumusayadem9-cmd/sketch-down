//! Finding what keeps a group from being a solid.

use super::Doc;
use crate::model::Model;
use crate::model::solid::Flaw;
use glam::{DAffine3, DVec3};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum FaultKind {
    /// Edges beside one face only: the rim of a hole.
    Open,
    /// Edges beside no face.
    Loose,
    /// Edges beside more than two faces.
    Crowded,
    /// Lines along which faces run through each other.
    Crossing,
}

/// One connected run of faulty lines, in active coordinates.
#[derive(Clone, PartialEq, Debug)]
pub struct Fault {
    pub kind: FaultKind,
    pub lines: Vec<(DVec3, DVec3)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Findings {
    pub faults: Vec<Fault>,
    /// Groups inside, which a solid must not have.
    pub nested: usize,
    /// It has no faces at all.
    pub empty: bool,
    /// Closed, but inside and outside cannot be told apart.
    pub twisted: bool,
}

impl Findings {
    pub fn solid(&self) -> bool {
        self.faults.is_empty() && self.nested == 0 && !self.empty && !self.twisted
    }
}

/// Splits lines into runs that hang together at their ends.
fn runs(edges: Vec<(u32, u32)>) -> Vec<Vec<(u32, u32)>> {
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        at.entry(*a).or_default().push(i);
        at.entry(*b).or_default().push(i);
    }
    let mut seen = vec![false; edges.len()];
    let mut out = vec![];
    for i in 0..edges.len() {
        let (mut todo, mut run) = (vec![i], vec![]);
        while let Some(k) = todo.pop() {
            if !std::mem::replace(&mut seen[k], true) {
                run.push(edges[k]);
                todo.extend([edges[k].0, edges[k].1].iter().flat_map(|v| &at[v]));
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
    }
    out
}

fn faults(m: &Model) -> Vec<Fault> {
    let ef = m.edge_faces();
    let mut kinds: BTreeMap<FaultKind, Vec<(u32, u32)>> = BTreeMap::new();
    for (i, e) in m.edges() {
        let kind = match ef.get(&i).map_or(0, Vec::len) {
            0 => FaultKind::Loose,
            1 => FaultKind::Open,
            2 => continue,
            _ => FaultKind::Crowded,
        };
        kinds.entry(kind).or_default().push((e.a, e.b));
    }
    let mut out = vec![];
    for (kind, edges) in kinds {
        let lines = |r: Vec<(u32, u32)>| r.into_iter().map(|(a, b)| (m.v(a), m.v(b))).collect();
        out.extend(runs(edges).into_iter().map(|r| Fault { kind, lines: lines(r) }));
    }
    let lines = m.crossing_lines();
    if !lines.is_empty() {
        out.push(Fault { kind: FaultKind::Crossing, lines });
    }
    out
}

impl Doc {
    /// Examines a definition where it is placed: the active one, or that of an instance here.
    pub fn inspect(&self, def: usize) -> Option<Findings> {
        let m = if def == self.active() {
            self.model.clone()
        } else {
            let x = self.insts.iter().find(|x| x.def == def)?;
            self.placed(x, &DAffine3::IDENTITY, self.parts(def).0)
        };
        let faults = faults(&m);
        let empty = m.faces().next().is_none();
        let twisted = faults.is_empty() && !empty && m.flaw() == Some(Flaw::Twisted);
        Some(Findings { faults, nested: self.parts(def).1.len(), empty, twisted })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add_box, grouped, set};
    use super::*;
    use glam::dvec3;

    fn kinds(f: &Findings) -> Vec<(FaultKind, usize)> {
        f.faults.iter().map(|f| (f.kind, f.lines.len())).collect()
    }

    #[test]
    fn every_hole_is_found_by_itself() {
        let mut d = grouped(false);
        d.transform_insts(&set([0]), &DAffine3::from_scale_rotation_translation(
            dvec3(-2., 1., 1.),
            glam::DQuat::from_rotation_z(0.4),
            DVec3::Y,
        ));
        let def = d.insts[0].def;
        assert!(d.inspect(def).unwrap().solid());
        d.enter(0);
        for up in [1.0, -1.0] {
            let f = d.model.faces().find(|(_, f)| f.n.z * up > 0.5).unwrap().0;
            d.model.erase_faces([f]);
        }
        d.model.draw(&[(dvec3(5., 5., 5.), dvec3(6., 5., 5.))], false);
        let inside = d.inspect(def).unwrap();
        assert_eq!(kinds(&inside), [(FaultKind::Open, 4), (FaultKind::Open, 4), (FaultKind::Loose, 1)]);
        d.exit();
        let outside = d.inspect(def).unwrap();
        assert_eq!(kinds(&outside), kinds(&inside));
        // Shown where the group is.
        let (lo, hi) = d.inst_bounds(0).unwrap();
        for p in outside.faults.iter().flat_map(|f| &f.lines).flat_map(|l| [l.0, l.1]) {
            assert!(p.cmpge(lo - 1e-9).all() && p.cmple(hi + 1e-9).all());
        }
        assert_eq!(d.inspect(99), None);
    }

    #[test]
    fn walls_inside_and_groups_inside_are_found() {
        let mut d = Doc::default();
        assert!(d.inspect(0).unwrap().empty);
        add_box(&mut d, 0.0);
        // A wall across the box.
        let p = [dvec3(0.5, 0., 0.), dvec3(0.5, 1., 0.), dvec3(0.5, 1., 1.), dvec3(0.5, 0., 1.)];
        d.model.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
        assert_eq!(kinds(&d.inspect(0).unwrap()), [(FaultKind::Crowded, 4)]);
        let d = grouped(false);
        let f = d.inspect(0).unwrap();
        assert_eq!((f.nested, f.empty, f.solid()), (1, true, false));
    }
}
