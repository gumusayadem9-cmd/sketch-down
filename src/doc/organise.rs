//! Keeping order in the document: tags, locks, the tree of groups, its axes, its scale.

use super::{Doc, Inst};
use crate::frame::usable;
use crate::note::{Note, What};
use glam::{DAffine3, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

impl Doc {
    // ---- tags --------------------------------------------------------------------------

    /// Replaces every tag in use, in all definitions.
    pub fn retag(&mut self, new: impl Fn(u32) -> u32) {
        let others = |insts: &mut [Inst], notes: &mut [Note]| {
            let mut any = false;
            for t in insts.iter_mut().map(|i| &mut i.tag).chain(notes.iter_mut().map(|n| &mut n.tag)).filter(|t| **t > 0) {
                let n = new(*t);
                any |= n != *t;
                *t = n;
            }
            any
        };
        self.model.retag(&new);
        others(&mut self.insts, &mut self.notes);
        for d in &mut self.defs {
            let mut copy = (**d).clone();
            // Untouched definitions stay shared with the undo history.
            if copy.model.retag(&new) | others(&mut copy.insts, &mut copy.notes) {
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
        self.model.recoordinate(&back);
        self.insts.iter_mut().for_each(|i| i.xf = back * i.xf);
        self.notes.iter_mut().for_each(|n| n.transform(&back, true, |a| a.p));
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
    /// The scene's axes in the world.
    pub fn root(&self) -> DAffine3 {
        self.root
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
        self.relink();
        self.transform_notes(&base, &(0..base.notes.len() as u32).filter(|i| !matches!(base.notes[*i as usize].what, What::Screen { .. })).collect(), &xf);
        true
    }
}
