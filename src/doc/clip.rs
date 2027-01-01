//! Cut, copy and paste between definitions and documents.

use super::{Def, Doc, Id, Inst, Parts};
use crate::frame::usable;
use glam::{DAffine3, DVec3};
use crate::section::Sections;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Copied things with every definition they need, independent of the document they came from.
#[derive(Clone)]
pub struct Clip {
    /// The copied things are its scene.
    content: Doc,
    /// Where that was in the world.
    xf: DAffine3,
}

impl Clip {
    /// Extent in the coordinates it was copied in. Section planes and notes only count when
    /// there is nothing else.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let c = &self.content;
        c.def_bounds(0, DAffine3::IDENTITY).or_else(|| {
            let notes = c.notes.iter().flat_map(|n| n.anchors()).map(|a| a.p);
            let all = c.sections.list.iter().map(|s| s.p).chain(notes);
            all.map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        })
    }
    pub fn content(&self) -> &Doc {
        &self.content
    }
    /// With the numbers that its tags have in `doc`, which is given those it lacks.
    fn retagged(&self, doc: &mut Doc) -> Cow<'_, Self> {
        let used = self.content.used_tags();
        if Arc::ptr_eq(&self.content.tags, &doc.tags) || used.iter().all(|t| self.content.tags.get(*t) == doc.tags.get(*t)) {
            return Cow::Borrowed(self);
        }
        let new = Arc::make_mut(&mut doc.tags).adopt(&self.content.tags, &used);
        let mut clip = self.clone();
        clip.content.retag(|t| new.get(&t).copied().unwrap_or(0));
        Cow::Owned(clip)
    }
    /// Puts it into `doc`'s active definition exactly where it was copied.
    pub fn in_place(&self, doc: &Doc) -> DAffine3 {
        doc.xf().inverse() * self.xf
    }
}

impl Doc {
    pub fn copy(&self, faces: &HashSet<u32>, edges: &HashSet<u32>, insts: &HashSet<u32>) -> Clip {
        self.copy_parts(&Parts { faces: faces.clone(), edges: edges.clone(), insts: insts.clone(), ..Parts::default() })
    }
    pub fn copy_parts(&self, p: &Parts) -> Clip {
        let Parts { faces, edges, insts, .. } = p;
        let notes = self.loose_notes(&p.notes);
        let mut content = self.clone();
        content.check_in();
        content.path.clear();
        (content.root, content.notes) = (DAffine3::IDENTITY, notes);
        content.model = self.model.extract(faces, edges);
        let held = self.insts.iter().enumerate().filter(|(i, _)| insts.contains(&(*i as u32)));
        content.insts = held.map(|(_, x)| *x).collect();
        let planes = self.sections.list.iter().enumerate().filter(|(i, _)| p.sections.contains(&(*i as u32)));
        content.sections = Sections { list: planes.map(|x| x.1.clone()).collect(), active: None };
        Clip { content, xf: self.xf() }
    }
    /// Adds a clip to the active definition and returns its instances. Notes and section planes,
    /// which do not cut at first, come after those already there. Refuses, changing nothing, when a component would end up inside itself or something would be flat.
    pub fn paste(&mut self, clip: &Clip, by: &DAffine3) -> Option<Vec<u32>> {
        let mut d = self.clone();
        let clip = &clip.retagged(&mut d);
        let mut known = HashMap::new();
        let first = d.insts.len() as u32;
        for x in &clip.content.insts {
            let mut new = *x;
            (new.def, new.xf, new.key) = (d.adopt(&clip.content, x.def, &mut known), *by * x.xf, 0);
            if !usable(&new.xf) || !d.can_place(new.def) {
                return None;
            }
            d.insts.push(new);
        }
        if !clip.content.model.is_empty() {
            if !usable(by) {
                return None;
            }
            d.model.append(&clip.content.model, by);
        }
        d.adopt_materials(&clip.content);
        d.put_notes(&clip.content.notes, by);
        if !clip.content.sections.is_empty() {
            if !usable(by) {
                return None;
            }
            let mut new = d.renumbered(&clip.content.sections).list;
            new.iter_mut().for_each(|s| s.transform(by));
            d.sections.list.extend(new);
        }
        *self = d;
        Some((first..self.insts.len() as u32).collect())
    }
    /// The definition here that stands for one of `from`'s. Components are recognised
    /// again, so that copies stay linked; a group is shared only while it is unchanged.
    fn adopt(&mut self, from: &Doc, def: usize, known: &mut HashMap<usize, usize>) -> usize {
        if let Some(&k) = known.get(&def) {
            return k;
        }
        let src = &from.defs[def];
        let own = self.defs.iter().position(|d| d.id == src.id);
        let own = own.filter(|&k| src.component || (Arc::ptr_eq(&self.defs[k], src) && self.can_place(k)));
        let k = own.unwrap_or_else(|| {
            let insts = src.insts.iter().map(|x| Inst { def: self.adopt(from, x.def, known), ..*x }).collect();
            let refs = self.refs();
            let taken = self.defs.iter().zip(refs).any(|(d, r)| r > 0 && d.name == src.name);
            let name = if taken { self.next_name(&src.name) } else { src.name.clone() };
            let id = if src.component { src.id } else { Id::default() };
            let sections = self.renumbered(&src.sections);
            self.defs.push(Arc::new(Def { name, id, insts, sections, ..(**src).clone() }));
            self.defs.len() - 1
        });
        known.insert(def, k);
        k
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add_box, grouped, near, nested, raise, set, shift, skewed, total, world_verts};
    use super::*;

    fn all(d: &Doc) -> Clip {
        let (f, e) = (d.model.faces().map(|x| x.0).collect(), d.model.edges().map(|x| x.0).collect());
        d.copy(&f, &e, &(0..d.insts.len() as u32).collect())
    }

    #[test]
    fn components_stay_linked_and_groups_do_not() {
        for (component, volume) in [(true, 4.0), (false, 3.0)] {
            let mut d = grouped(component);
            let clip = d.copy(&set([]), &set([]), &set([0]));
            assert_eq!(d.paste(&clip, &shift(5.)), Some(vec![1]));
            assert_eq!(d.insts[0].def == d.insts[1].def, true);
            d.enter(1);
            raise(&mut d);
            d.exit();
            near(total(&d), volume);
            // Pasting again after the edit: a component follows it, a group is as it was copied.
            d.paste(&clip, &shift(10.)).unwrap();
            near(total(&d), if component { 6.0 } else { 4.0 });
        }
    }

    #[test]
    fn a_changed_group_is_pasted_as_it_was() {
        let mut d = grouped(false);
        let clip = all(&d);
        d.enter(0);
        raise(&mut d);
        d.exit();
        d.paste(&clip, &shift(3.)).unwrap();
        near(total(&d), 3.0);
        assert_ne!(d.name(d.insts[0].def), d.name(d.insts[1].def));
    }

    #[test]
    fn nothing_is_pasted_into_itself() {
        let mut d = grouped(true);
        let clip = d.copy(&set([]), &set([]), &set([0]));
        d.enter(0);
        assert!(d.paste(&clip, &shift(1.)).is_none());
        assert_eq!((d.insts.len(), d.defs.len()), (0, 2));
        d.exit();
        // Nor by way of a group around it, not even an older version of that group.
        let i = d.make_group(&set([]), &set([]), &set([0]), false, "Outer").unwrap();
        let clip = d.copy(&set([]), &set([]), &set([i as u32]));
        d.enter(i);
        add_box(&mut d, 7.0);
        d.enter(0);
        assert!(d.paste(&clip, &shift(1.)).is_none());
        // A group, on the other hand, may hold a copy of itself.
        d.exit();
        assert!(d.paste(&clip, &shift(1.)).is_some());
        near(total(&d), 3.0);
        assert!(Doc::from_json(&d.to_json().unwrap()).is_ok());
    }

    #[test]
    fn paste_in_place_across_groups() {
        // Copied deep inside a skewed group, put back into the scene and into another group.
        let (mut d, _) = nested();
        d.enter(0);
        d.enter(1);
        let clip = all(&d);
        let here: Vec<_> = {
            let mut e = Doc::default();
            e.paste(&clip, &clip.in_place(&e)).unwrap();
            near(e.model.volume().unwrap(), 6.0 * 1.5);
            world_verts(&e)
        };
        d.exit();
        d.exit();
        let mut e = grouped(false);
        assert!(e.transform_insts(&set([0]), &skewed()));
        e.enter(0);
        let old: Vec<_> = world_verts(&e);
        e.paste(&clip, &clip.in_place(&e)).unwrap();
        let mut both = [old, here].concat();
        both.sort_unstable();
        for (a, b) in world_verts(&e).iter().zip(&both) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() <= 1), "{a:?} {b:?}");
        }
    }

    #[test]
    fn between_documents() {
        let (d, v) = nested();
        let clip = all(&d);
        let mut e = grouped(true);
        e.paste(&clip, &shift(0.)).unwrap();
        near(total(&e), v + 1.0);
        // The second time the component is known already; names stay unique.
        e.paste(&clip, &shift(50.)).unwrap();
        near(total(&e), 2.0 * v + 1.0);
        let names: Vec<&str> = e.components().iter().map(|c| e.name(c.0)).collect();
        assert_eq!(names.len(), 2);
        assert_ne!(names[0], names[1]);
        assert_eq!(e.components().iter().map(|c| c.1).max(), Some(4));
        e.enter(1);
        e.enter(0);
        raise(&mut e);
        e.exit();
        e.exit();
        assert!(total(&e) > 2.0 * v + 1.5);
        near(total(&Doc::from_json(&e.to_json().unwrap()).unwrap()), total(&e));
    }
}
