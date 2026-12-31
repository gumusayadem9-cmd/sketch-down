//! The document: definitions (groups and components), their instances, and
//! which one is being edited.
//!
//! Definition 0 is the scene itself. The definition being edited is checked out
//! into `model` / `insts`, so tools only ever see one plain `Model`, expressed
//! in that definition's own coordinates.

use crate::geom::EPS;
use crate::model::Model;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inst {
    pub def: usize,
    pub at: DVec3,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Def {
    pub name: String,
    /// Copies of a component change together; copies of a group are independent.
    #[serde(default)]
    pub component: bool,
    pub model: Model,
    #[serde(default)]
    pub insts: Vec<Inst>,
}

/// Definitions are shared, so cloning a document for undo copies only the active model.
#[derive(Clone)]
pub struct Doc {
    defs: Vec<Arc<Def>>,
    /// Instance indices leading from the scene to the active definition.
    path: Vec<usize>,
    pub model: Model,
    pub insts: Vec<Inst>,
}

/// Where a piece of geometry sits relative to the active definition.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// Inside instance `i` of the active definition.
    Inst(usize),
    /// Elsewhere in the scene.
    Outside,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    defs: Vec<Def>,
}

impl Default for Doc {
    fn default() -> Self {
        Self::from_model(Model::default())
    }
}

impl Doc {
    pub fn from_model(model: Model) -> Self {
        Self { defs: vec![Arc::default()], path: vec![], model, insts: vec![] }
    }

    // ---- structure --------------------------------------------------------

    pub fn active(&self) -> usize {
        self.path.iter().fold(0, |d, &i| self.defs[d].insts[i].def)
    }
    /// Position of the active definition in the scene.
    pub fn origin(&self) -> DVec3 {
        let mut d = 0;
        let mut o = DVec3::ZERO;
        for &i in &self.path {
            let inst = self.defs[d].insts[i];
            o += inst.at;
            d = inst.def;
        }
        o
    }
    pub fn depth(&self) -> usize {
        self.path.len()
    }
    /// Names from the scene's first group down to the active one.
    pub fn trail(&self) -> Vec<&str> {
        let mut d = 0;
        let step = |&i: &usize| {
            d = self.defs[d].insts[i].def;
            &self.defs[d].name[..]
        };
        self.path.iter().map(step).collect()
    }
    pub fn name(&self, def: usize) -> &str {
        &self.defs[def].name
    }
    pub fn rename(&mut self, def: usize, name: String) {
        Arc::make_mut(&mut self.defs[def]).name = name;
    }
    pub fn is_component(&self, def: usize) -> bool {
        self.defs[def].component
    }
    /// Geometry of a definition, taking the checked-out copy when it is active.
    fn parts(&self, def: usize) -> (&Model, &[Inst]) {
        if def == self.active() {
            (&self.model, &self.insts)
        } else {
            (&self.defs[def].model, &self.defs[def].insts)
        }
    }
    fn check_in(&mut self) {
        let a = self.active();
        let d = Arc::make_mut(&mut self.defs[a]);
        d.model = self.model.clone();
        d.insts = self.insts.clone();
    }
    fn check_out(&mut self) {
        let d = &self.defs[self.active()];
        (self.model, self.insts) = (d.model.clone(), d.insts.clone());
    }
    /// How often each definition is referenced by something still in use.
    fn refs(&self) -> Vec<usize> {
        let mut n = vec![0; self.defs.len()];
        let mut seen = vec![false; self.defs.len()];
        let mut todo = vec![0];
        seen[0] = true;
        while let Some(d) = todo.pop() {
            for i in self.parts(d).1 {
                n[i.def] += 1;
                if !std::mem::replace(&mut seen[i.def], true) {
                    todo.push(i.def);
                }
            }
        }
        n
    }
    pub fn count(&self, def: usize) -> usize {
        self.refs()[def]
    }
    /// Components in use, as (definition, number of references).
    pub fn components(&self) -> Vec<(usize, usize)> {
        let r = self.refs();
        (1..self.defs.len()).filter(|&d| self.defs[d].component && r[d] > 0).map(|d| (d, r[d])).collect()
    }
    /// Whether an instance of `def` may be put into the active definition without a cycle.
    pub fn can_place(&self, def: usize) -> bool {
        let a = self.active();
        let mut todo = vec![def];
        while let Some(d) = todo.pop() {
            if d == a {
                return false;
            }
            todo.extend(self.parts(d).1.iter().map(|i| i.def));
        }
        true
    }

    // ---- traversal ----------------------------------------------------------

    /// Visits a definition's whole content, nested instances included.
    pub fn visit<'a>(&'a self, def: usize, at: DVec3, f: &mut dyn FnMut(&'a Model, DVec3)) {
        let (m, insts) = self.parts(def);
        f(m, at);
        for i in insts {
            self.visit(i.def, at + i.at, f);
        }
    }
    /// Visits everything except the active model itself, in active coordinates.
    pub fn visit_rest<'a>(&'a self, f: &mut dyn FnMut(&'a Model, DVec3, Place)) {
        let (mut d, mut at) = (0, -self.origin());
        for &step in &self.path {
            let def = &self.defs[d];
            f(&def.model, at, Place::Outside);
            for (_, x) in def.insts.iter().enumerate().filter(|(i, _)| *i != step) {
                self.visit(x.def, at + x.at, &mut |m, p| f(m, p, Place::Outside));
            }
            at += def.insts[step].at;
            d = def.insts[step].def;
        }
        for (i, x) in self.insts.iter().enumerate() {
            self.visit(x.def, x.at, &mut |m, p| f(m, p, Place::Inst(i)));
        }
    }
    /// The complete scene in world coordinates.
    pub fn flat(&self) -> Vec<(&Model, DVec3)> {
        let mut v = vec![];
        self.visit(0, DVec3::ZERO, &mut |m, at| v.push((m, at)));
        v
    }
    pub fn inst_bounds(&self, i: usize) -> Option<(DVec3, DVec3)> {
        let x = self.insts.get(i)?;
        let mut b: Option<(DVec3, DVec3)> = None;
        self.visit(x.def, x.at, &mut |m, at| {
            if let Some((l, h)) = m.bounds() {
                let (l, h) = (l + at, h + at);
                b = Some(b.map_or((l, h), |(a, c)| (a.min(l), c.max(h))));
            }
        });
        b
    }
    /// Volume of an instance whose parts are all closed.
    pub fn inst_volume(&self, i: usize) -> Option<f64> {
        let mut v = Some(0.0);
        self.visit(self.insts.get(i)?.def, DVec3::ZERO, &mut |m, _| {
            if !m.is_empty() {
                v = v.zip(m.volume()).map(|(a, b)| a + b);
            }
        });
        v.filter(|v| *v > 0.0)
    }

    // ---- editing ---------------------------------------------------------------

    /// Starts editing instance `i`. A copied group becomes independent first.
    pub fn enter(&mut self, i: usize) {
        let Some(def) = self.insts.get(i).map(|x| x.def) else { return };
        if !self.defs[def].component {
            self.make_unique(i);
        }
        self.check_in();
        self.path.push(i);
        self.check_out();
    }
    /// Returns to the enclosing definition; an emptied group vanishes.
    pub fn exit(&mut self) -> bool {
        if self.path.is_empty() {
            return false;
        }
        let def = self.active();
        self.check_in();
        self.path.pop();
        self.check_out();
        let d = &self.defs[def];
        if d.model.is_empty() && d.insts.is_empty() {
            self.insts.retain(|x| x.def != def);
        }
        true
    }
    /// Gives an instance its own copy of a shared definition.
    pub fn make_unique(&mut self, i: usize) {
        let def = self.insts[i].def;
        if self.count(def) > 1 {
            let copy = Def { name: self.next_name(&self.defs[def].name), ..(*self.defs[def]).clone() };
            self.defs.push(Arc::new(copy));
            self.insts[i].def = self.defs.len() - 1;
        }
    }
    /// "Grup 1" → the lowest free "Grup n".
    fn next_name(&self, like: &str) -> String {
        let stem = like.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        let refs = self.refs();
        let taken = |n: &str| self.defs.iter().zip(&refs).any(|(d, r)| *r > 0 && d.name == n);
        (1..).map(|k| format!("{stem} {k}")).find(|n| !taken(n)).unwrap()
    }
    /// Moves geometry and instances into a new definition; returns its instance.
    pub fn make_group(
        &mut self,
        faces: &HashSet<u32>,
        edges: &HashSet<u32>,
        insts: &HashSet<u32>,
        component: bool,
        stem: &str,
    ) -> Option<usize> {
        // Turning one existing group into a component needs no extra nesting.
        if let (true, true, 1) = (faces.is_empty(), edges.is_empty(), insts.len()) {
            let i = *insts.iter().next().unwrap() as usize;
            let def = self.insts[i].def;
            if component && !self.defs[def].component {
                self.make_unique(i);
                let name = self.next_name(stem);
                let d = Arc::make_mut(&mut self.defs[self.insts[i].def]);
                (d.component, d.name) = (true, name);
                return Some(i);
            }
        }
        let boxes = insts.iter().filter_map(|&i| self.inst_bounds(i as usize).map(|b| b.0));
        let low = boxes.reduce(DVec3::min);
        let mut model = self.model.detach(faces, edges);
        let at = [model.bounds().map(|b| b.0), low].into_iter().flatten().reduce(DVec3::min)?;
        let all: HashSet<u32> = model.verts().map(|v| v.0).collect();
        model.translate(&all, -at);
        let (inner, outer): (Vec<_>, Vec<_>) =
            self.insts.iter().enumerate().partition(|(i, _)| insts.contains(&(*i as u32)));
        let inner = inner.into_iter().map(|(_, x)| Inst { at: x.at - at, ..*x }).collect();
        let outer = outer.into_iter().map(|(_, x)| *x).collect();
        let name = self.next_name(stem);
        self.insts = outer;
        self.defs.push(Arc::new(Def { name, component, model, insts: inner }));
        self.insts.push(Inst { def: self.defs.len() - 1, at });
        Some(self.insts.len() - 1)
    }
    /// Dissolves instances into the active definition.
    pub fn explode(&mut self, which: &HashSet<u32>) {
        let old = std::mem::take(&mut self.insts);
        let mut add = vec![];
        for (i, x) in old.into_iter().enumerate() {
            if which.contains(&(i as u32)) {
                let d = self.defs[x.def].clone();
                self.model.append(&d.model, x.at);
                add.extend(d.insts.iter().map(|y| Inst { at: y.at + x.at, ..*y }));
            } else {
                self.insts.push(x);
            }
        }
        self.insts.extend(add);
    }
    pub fn remove_insts(&mut self, which: &HashSet<u32>) {
        let mut i = 0;
        self.insts.retain(|_| {
            i += 1;
            !which.contains(&(i - 1))
        });
    }
    /// Copies instances; returns the new indices.
    pub fn copy_insts(&mut self, which: &HashSet<u32>, by: DVec3) -> Vec<u32> {
        let new: Vec<Inst> = self
            .insts
            .iter()
            .enumerate()
            .filter(|(i, _)| which.contains(&(*i as u32)))
            .map(|(_, x)| Inst { at: x.at + by, ..*x })
            .collect();
        let first = self.insts.len() as u32;
        self.insts.extend(new);
        (first..self.insts.len() as u32).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.model.is_empty() && self.insts.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.model.bytes() + self.insts.len() * 32 + self.defs.len() * 8 + 256
    }

    // ---- persistence --------------------------------------------------------------

    pub fn to_json(&self) -> serde_json::Result<String> {
        let mut d = self.clone();
        d.check_in();
        let refs = d.refs();
        // Leave deleted definitions out.
        let mut map = vec![usize::MAX; d.defs.len()];
        let live: Vec<usize> = (0..d.defs.len()).filter(|&i| i == 0 || refs[i] > 0).collect();
        for (new, &old) in live.iter().enumerate() {
            map[old] = new;
        }
        let defs = live
            .iter()
            .map(|&i| {
                let mut x = (*d.defs[i]).clone();
                x.insts.iter_mut().for_each(|y| y.def = map[y.def]);
                x
            })
            .collect();
        serde_json::to_string(&File { version: 2, defs })
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Probe {
            version: Option<u32>,
        }
        let probe: Probe = serde_json::from_str(s).map_err(|e| e.to_string())?;
        match probe.version {
            // The first release stored a bare model.
            None => return Model::from_json(s).map(Self::from_model),
            Some(2) => {}
            Some(v) => return Err(format!("unsupported file version {v}")),
        }
        let file: File = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let n = file.defs.len();
        if n == 0 {
            return Err("empty document".into());
        }
        let mut defs = vec![];
        for mut d in file.defs {
            if d.insts.iter().any(|i| i.def == 0 || i.def >= n || !i.at.is_finite()) {
                return Err("invalid instance".into());
            }
            d.model = d.model.validated()?;
            defs.push(Arc::new(d));
        }
        // Repeatedly drop definitions whose children are all known: leftovers are cyclic.
        let mut done = vec![false; n];
        loop {
            let ready: Vec<usize> =
                (0..n).filter(|&i| !done[i] && defs[i].insts.iter().all(|x| done[x.def])).collect();
            if ready.is_empty() {
                break;
            }
            ready.into_iter().for_each(|i| done[i] = true);
        }
        if done.contains(&false) {
            return Err("definition contains itself".into());
        }
        let mut doc = Self { defs, path: vec![], model: Model::default(), insts: vec![] };
        doc.check_out();
        Ok(doc)
    }
}

/// Twelve edges of a box, slightly inflated to stand clear of the content.
pub fn box_edges((lo, hi): (DVec3, DVec3)) -> Vec<(DVec3, DVec3)> {
    let gap = EPS + lo.distance(hi) * 0.003;
    let (lo, hi) = (lo - gap, hi + gap);
    let c = |i: usize| {
        DVec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    };
    (0..8).flat_map(|i| [1, 2, 4].into_iter().filter(move |b| i & b == 0).map(move |b| (c(i), c(i | b)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    fn set(i: impl IntoIterator<Item = u32>) -> HashSet<u32> {
        i.into_iter().collect()
    }
    fn add_box(d: &mut Doc, x: f64) {
        let p = [dvec3(x, 0., 0.), dvec3(x + 1., 0., 0.), dvec3(x + 1., 1., 0.), dvec3(x, 1., 0.)];
        let old: HashSet<u32> = d.model.faces().map(|f| f.0).collect();
        d.model.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let f = d.model.faces().map(|f| f.0).find(|f| !old.contains(f)).unwrap();
        d.model.push_pull(f, 1.0);
    }
    /// A box at x = 1 turned into a group or component.
    fn grouped(component: bool) -> Doc {
        let mut d = Doc::default();
        add_box(&mut d, 1.0);
        let f = d.model.faces().map(|f| f.0).collect();
        d.make_group(&f, &set([]), &set([]), component, "G").unwrap();
        d
    }
    fn total(d: &Doc) -> f64 {
        d.flat().iter().filter_map(|(m, _)| m.volume()).sum()
    }
    fn raise(d: &mut Doc) {
        let f = d.model.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
        d.model.push_pull(f, 1.0);
    }

    #[test]
    fn grouping_isolates_geometry() {
        let mut d = grouped(false);
        assert!(d.model.is_empty());
        assert_eq!(d.insts[0].at, dvec3(1., 0., 0.));
        // A touching box no longer sticks to it.
        add_box(&mut d, 2.0);
        assert_eq!(d.model.volume(), Some(1.0));
        assert_eq!(d.inst_bounds(0).unwrap().1.x.round(), 2.0);
        assert_eq!(total(&d), 2.0);
    }

    #[test]
    fn component_copies_change_together_group_copies_do_not() {
        for (component, volume) in [(true, 4.0), (false, 3.0)] {
            let mut d = grouped(component);
            assert_eq!(d.copy_insts(&set([0]), dvec3(5., 0., 0.)), [1]);
            d.enter(1);
            assert_eq!(d.origin(), dvec3(6., 0., 0.));
            raise(&mut d);
            assert_eq!(total(&d), volume);
            assert!(d.exit());
            assert_eq!(total(&d), volume);
            assert_eq!(d.count(d.insts[0].def), if component { 2 } else { 1 });
        }
    }

    #[test]
    fn make_unique_separates_components() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), dvec3(5., 0., 0.));
        d.make_unique(1);
        d.enter(1);
        raise(&mut d);
        d.exit();
        assert_eq!(total(&d), 3.0);
        assert_ne!(d.name(d.insts[0].def), d.name(d.insts[1].def));
    }

    #[test]
    fn nesting_and_explode() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), dvec3(3., 0., 0.));
        let i = d.make_group(&set([]), &set([]), &set([0, 1]), false, "Outer").unwrap();
        assert_eq!((d.insts.len(), total(&d)), (1, 2.0));
        d.enter(i);
        assert_eq!(d.insts.len(), 2);
        assert!(!d.can_place(d.active()));
        d.enter(1);
        assert_eq!(d.origin(), dvec3(4., 0., 0.));
        assert_eq!(d.trail().len(), 2);
        // Nothing may contain itself, directly or through the outer group.
        assert!(!d.can_place(d.active()));
        let mut outside = 0;
        d.visit_rest(&mut |m, at, p| {
            assert_eq!(p, Place::Outside);
            if !m.is_empty() {
                assert_eq!(at, dvec3(-3., 0., 0.));
                outside += 1;
            }
        });
        assert_eq!(outside, 1);
        d.exit();
        d.exit();
        d.explode(&set([0]));
        assert_eq!(d.insts.len(), 2);
        assert_eq!(d.insts[1].at, dvec3(4., 0., 0.));
        d.explode(&set([0, 1]));
        assert_eq!((d.insts.len(), d.model.volume()), (0, Some(2.0)));
    }

    #[test]
    fn group_becomes_component_without_nesting() {
        let mut d = grouped(false);
        d.make_group(&set([]), &set([]), &set([0]), true, "C").unwrap();
        assert_eq!(d.components(), [(d.insts[0].def, 1)]);
        assert_eq!(total(&d), 1.0);
    }

    #[test]
    fn emptied_group_disappears() {
        let mut d = grouped(false);
        d.enter(0);
        let e = d.model.edges().map(|e| e.0).collect();
        d.model.erase_edges(&e);
        d.exit();
        assert!(d.is_empty());
    }

    #[test]
    fn json_round_trip() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), dvec3(5., 0., 0.));
        // Saved while editing inside, with one abandoned definition.
        d.make_unique(1);
        d.remove_insts(&set([1]));
        d.enter(0);
        raise(&mut d);
        let s = d.to_json().unwrap();
        let e = Doc::from_json(&s).unwrap();
        assert_eq!((e.defs.len(), e.depth(), e.insts.len()), (2, 0, 1));
        assert_eq!(total(&e), 2.0);
        // Files from the first version still open.
        let old = serde_json::to_string(&d.model).unwrap();
        assert_eq!(total(&Doc::from_json(&old).unwrap()), 2.0);
        let m = r#"{"verts":[],"edges":[],"faces":[]}"#;
        let cyc = format!(r#"{{"version":2,"defs":[{{"name":"","model":{m}}},{{"name":"","model":{m},"insts":[{{"def":1,"at":[0,0,0]}}]}}]}}"#);
        assert!(Doc::from_json(&cyc).is_err());
        assert!(Doc::from_json(r#"{"version":9}"#).is_err());
    }
}
