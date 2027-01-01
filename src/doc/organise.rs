//! Keeping order in the document: tags, locks, the tree of groups, its axes, its scale.

use super::{Def, Doc, Inst};
use crate::model::Model;
use serde::{Deserialize, Serialize};
use crate::frame::usable;
use crate::note::{Note, What};
use crate::section::Section;
use glam::{DAffine3, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

/// Things of the active definition, by kind.
#[derive(Clone, Default)]
pub struct Parts {
    pub faces: HashSet<u32>,
    pub edges: HashSet<u32>,
    pub insts: HashSet<u32>,
    pub notes: HashSet<u32>,
    pub sections: HashSet<u32>,
}

/// What is hidden in a definition; instances by their keys.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    pub def: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub insts: Vec<u32>,
    /// Section planes, by their numbers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<u32>,
}

impl Doc {
    // ---- tags --------------------------------------------------------------------------

    /// Replaces every tag in use, in all definitions.
    pub fn retag(&mut self, new: impl Fn(u32) -> u32) {
        let others = |insts: &mut [Inst], notes: &mut [Note], planes: &mut [Section]| {
            let mut any = false;
            let all = insts.iter_mut().map(|i| &mut i.tag).chain(notes.iter_mut().map(|n| &mut n.tag)).chain(planes.iter_mut().map(|s| &mut s.tag));
            for t in all.filter(|t| **t > 0) {
                let n = new(*t);
                any |= n != *t;
                *t = n;
            }
            any
        };
        self.model.retag(&new);
        others(&mut self.insts, &mut self.notes, &mut self.sections.list);
        for d in &mut self.defs {
            let mut copy = (**d).clone();
            // Untouched definitions stay shared with the undo history.
            if copy.model.retag(&new) | others(&mut copy.insts, &mut copy.notes, &mut copy.sections.list) {
                *d = Arc::new(copy);
            }
        }
    }
    /// Tags that something in use has.
    pub fn used_tags(&self) -> HashSet<u32> {
        let refs = self.refs();
        let mut used = HashSet::new();
        for d in (0..self.defs.len()).filter(|&d| d == 0 || refs[d] > 0) {
            let (m, insts) = self.parts(d);
            used.extend(m.tags());
            used.extend(self.sections_of(d).list.iter().map(|s| s.tag));
            used.extend(insts.iter().map(|i| i.tag).chain(self.notes_of(d).iter().map(|n| n.tag)));
        }
        used.remove(&0);
        used
    }
    /// What has the tag has none afterwards.
    pub fn remove_tag(&mut self, tag: u32) {
        Arc::make_mut(&mut self.tags).list.retain(|t| t.id != tag);
        self.retag(|t| if t == tag { 0 } else { t });
    }

    pub fn set_tag(&mut self, which: &Parts, tag: u32) {
        self.model.set_tag(&which.faces, &which.edges, tag);
        self.insts.iter_mut().zip(0..).filter(|(_, i)| which.insts.contains(i)).for_each(|(x, _)| x.tag = tag);
        self.notes.iter_mut().zip(0..).filter(|(_, i)| which.notes.contains(i)).for_each(|(n, _)| n.tag = tag);
        self.sections.list.iter_mut().zip(0..).filter(|(_, i)| which.sections.contains(i)).for_each(|(s, _)| s.tag = tag);
    }

    // ---- what scenes remember ---------------------------------------------------------------

    fn parts_mut(&mut self, def: usize) -> (&mut Model, &mut Vec<Inst>) {
        if def == self.active() {
            return (&mut self.model, &mut self.insts);
        }
        let d = Arc::make_mut(&mut self.defs[def]);
        (&mut d.model, &mut d.insts)
    }
    /// What is hidden in every definition in use, those with nothing hidden as well.
    /// Instances get a key for it, so that they are found again when others come or go.
    pub fn hidden(&mut self) -> Vec<Hidden> {
        let refs = self.refs();
        let live = (0..self.defs.len()).filter(|&d| d == 0 || refs[d] > 0);
        let of = |def| {
            if self.parts(def).1.iter().any(|i| i.hidden > 0 && i.key == 0) {
                let insts = self.parts_mut(def).1;
                let mut next = insts.iter().map(|x| x.key).max().unwrap_or(0);
                for i in insts.iter_mut().filter(|i| i.hidden > 0 && i.key == 0) {
                    next += 1;
                    i.key = next;
                }
            }
            let (m, insts) = self.parts(def);
            Hidden {
                def,
                edges: m.edges().filter(|(_, e)| e.hidden > 0).map(|x| x.0).collect(),
                faces: m.faces().filter(|(_, f)| f.hidden > 0).map(|x| x.0).collect(),
                insts: insts.iter().filter(|i| i.hidden > 0).map(|i| i.key).collect(),
                planes: self.sections_of(def).list.iter().filter(|s| s.hidden > 0).map(|s| s.id).collect(),
            }
        };
        live.map(of).collect()
    }
    /// Hides what the lists say and shows the rest. Definitions made since stay as they are.
    /// Returns whether that changed anything.
    pub fn set_hidden(&mut self, lists: &[Hidden]) -> bool {
        let mut any = false;
        let n = self.defs.len();
        for h in lists.iter().filter(|h| h.def < n) {
            let set = |v: &[u32]| v.iter().copied().collect::<HashSet<u32>>();
            let (edges, faces, keys) = (set(&h.edges), set(&h.faces), set(&h.insts));
            let (m, insts) = self.parts(h.def);
            let same = m.edges().all(|(i, e)| (e.hidden > 0) == edges.contains(&i))
                && m.faces().all(|(i, f)| (f.hidden > 0) == faces.contains(&i))
                && insts.iter().all(|i| (i.hidden > 0) == keys.contains(&i.key))
                && self.sections_of(h.def).list.iter().all(|s| (s.hidden > 0) == h.planes.contains(&s.id));
            if same {
                continue;
            }
            any = true;
            let (m, insts) = self.parts_mut(h.def);
            m.hide_only(&edges, &faces);
            insts.iter_mut().for_each(|i| i.hidden = if keys.contains(&i.key) { i.hidden.max(1) } else { 0 });
            let planes = if h.def == self.active() { &mut self.sections } else { &mut Arc::make_mut(&mut self.defs[h.def]).sections };
            planes.list.iter_mut().for_each(|s| s.hidden = if h.planes.contains(&s.id) { s.hidden.max(1) } else { 0 });
        }
        any
    }

    // ---- the tree ------------------------------------------------------------------------------

    /// Instances leading from the scene to the active definition.
    pub fn path(&self) -> &[usize] {
        &self.path
    }
    pub fn inside(&self, def: usize) -> &[Inst] {
        self.parts(def).1
    }
    /// The instance at the end of a path.
    pub fn inst_at(&self, path: &[usize]) -> Option<&Inst> {
        let (last, way) = path.split_last()?;
        let def = way.iter().try_fold(0, |d, &i| self.inside(d).get(i).map(|x| x.def))?;
        self.inside(def).get(*last)
    }
    /// Whether the instance or one that it is in is locked.
    pub fn locked_at(&self, path: &[usize]) -> bool {
        (1..=path.len()).any(|n| self.inst_at(&path[..n]).is_some_and(|i| i.locked))
    }
    /// Leaves the active definition. Should emptied groups vanish, the target is adapted.
    fn leave(&mut self, to: &mut Vec<usize>) {
        let (def, n) = (self.active(), self.path.len().saturating_sub(1));
        let holder = self.path[..n].iter().fold(0, |d, &i| self.defs[d].insts[i].def);
        let old: Vec<usize> = self.defs[holder].insts.iter().map(|i| i.def).collect();
        self.exit();
        if self.insts.len() < old.len() && to.starts_with(&self.path) && to.len() > n {
            if old.get(to[n]) == Some(&def) {
                to.truncate(n);
            } else {
                to[n] -= old[..to[n]].iter().filter(|d| **d == def).count();
            }
        }
    }
    /// Starts editing whatever is at the end of the path; returns where that is now.
    pub fn go(&mut self, to: &[usize]) -> Vec<usize> {
        let mut to = to.to_vec();
        while !to.starts_with(&self.path) {
            self.leave(&mut to);
        }
        while let Some(&i) = to.get(self.path.len()).filter(|i| **i < self.insts.len()) {
            self.enter(i);
        }
        self.path.clone()
    }
    /// Changes the instance at the end of a path, without going there for good.
    pub fn edit_at(&mut self, path: &[usize], f: impl FnOnce(&mut Doc, u32)) {
        let Some((&last, way)) = path.split_last() else { return };
        let back = self.path.clone();
        if self.go(way) == way && last < self.insts.len() {
            f(self, last as u32);
        }
        self.go(&back);
    }
    /// Moves the instance at the end of a path into what is at the end of `to`, which is being
    /// edited afterwards. It stays where it is in the world. Returns its new number, or `None`
    /// and changes nothing when it cannot go there.
    pub fn reparent(&mut self, path: &[usize], to: &[usize]) -> Option<u32> {
        let (&i, from) = path.split_last()?;
        if to == from || to.starts_with(path) || self.locked_at(path) || self.locked_at(to) {
            return None;
        }
        let mut d = self.clone();
        d.go(from);
        let x = *d.insts.get(i)?;
        let world = d.xf() * x.xf;
        if d.go(to) != to || !d.can_place(x.def) {
            return None;
        }
        let xf = d.xf().inverse() * world;
        if !usable(&xf) {
            return None;
        }
        d.insts.push(Inst { xf, key: 0, ..x });
        d.go(from);
        d.insts.remove(i);
        let mut to = to.to_vec();
        if to.starts_with(from) && to[from.len()] > i {
            to[from.len()] -= 1;
        }
        d.go(&to);
        *self = d;
        Some(self.insts.len() as u32 - 1)
    }

    // ---- locks ---------------------------------------------------------------------------

    pub fn lock_insts(&mut self, which: &HashSet<u32>, locked: bool) {
        for &i in which {
            self.insts.get_mut(i as usize).into_iter().for_each(|i| i.locked = locked);
        }
    }

    // ---- axes and scale ----------------------------------------------------------------------

    /// Gives the active definition other axes, placed by `a` in its present ones. Nothing
    /// moves in the world: everything in it is expressed in the new coordinates instead.
    pub fn set_axes(&mut self, a: &DAffine3) {
        let back = a.inverse();
        let active = self.active();
        let mut model = std::mem::take(&mut self.model);
        self.pinned(&mut model);
        model.recoordinate(&back);
        self.model = model;
        self.insts.iter_mut().for_each(|i| i.xf = back * i.xf);
        self.notes.iter_mut().for_each(|n| n.transform(&back, true, |a| a.p));
        self.sections.list.iter_mut().for_each(|s| s.transform(&back));
        if self.path.is_empty() {
            self.root *= *a;
            return;
        }
        for d in &mut self.defs {
            if d.insts.iter().any(|i| i.def == active) {
                Arc::make_mut(d).insts.iter_mut().filter(|i| i.def == active).for_each(|i| i.xf *= *a);
            }
        }
    }
    /// Puts the scene's own axes elsewhere in the world, whatever is being edited.
    pub fn set_root(&mut self, xf: DAffine3) {
        let path = self.path.clone();
        self.go(&[]);
        self.set_axes(&(self.root.inverse() * xf));
        // Without the rounding of going there and back.
        self.root = xf;
        self.go(&path);
    }
    /// The scene's axes in the world.
    pub fn root(&self) -> DAffine3 {
        self.root
    }
    /// Puts down a new component and returns its instance.
    pub fn add_component(&mut self, name: &str, model: Model, xf: DAffine3) -> usize {
        let taken = self.defs.iter().any(|d| d.name == name);
        let name = if taken { self.next_name(name) } else { name.into() };
        self.defs.push(Arc::new(Def { name, component: true, model, ..Default::default() }));
        self.insts.push(Inst::new(self.defs.len() - 1, xf));
        self.insts.len() - 1
    }
    /// Scales everything in the active definition about its origin. Refuses, changing
    /// nothing, when something would become too small or too large.
    pub fn rescale(&mut self, k: f64) -> bool {
        let xf = DAffine3::from_scale(DVec3::splat(k));
        let size = self.def_bounds(self.active(), DAffine3::IDENTITY).map_or(1.0, |(a, b)| a.distance(b));
        let fits = (1e-3..1e6).contains(&(size * k)) && self.insts.iter().all(|x| usable(&(xf * x.xf)));
        if !k.is_finite() || !fits {
            return false;
        }
        let base = self.clone();
        self.model.transform(&base.model.verts().map(|v| v.0).collect(), &xf);
        self.insts.iter_mut().for_each(|i| i.xf = xf * i.xf);
        self.sections.list.iter_mut().for_each(|s| s.transform(&xf));
        self.relink();
        self.transform_notes(&base, &(0..base.notes.len() as u32).filter(|i| !matches!(base.notes[*i as usize].what, What::Screen { .. })).collect(), &xf);
        true
    }
}
