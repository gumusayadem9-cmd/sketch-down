//! Documents made from everything another program's file says, and bringing a document
//! into another one with all that belongs to it.

use super::{Def, Doc, Inst};
use crate::frame::usable;
use crate::material::Materials;
use crate::model::Model;
use crate::note::Note;
use crate::page::Page;
use crate::section::Sections;
use crate::tags::{Folder, Tag, Tags};
use crate::units::Units;
use std::sync::Arc;

pub struct Part {
    pub name: String,
    pub component: bool,
    pub model: Model,
    pub insts: Vec<Inst>,
    pub notes: Vec<Note>,
    pub sections: Sections,
}

/// The first part is the scene; parts refer only to those before them, apart from it.
pub struct Whole {
    pub parts: Vec<Part>,
    pub materials: Materials,
    pub tags: Tags,
    pub units: Option<Units>,
}

impl Doc {
    pub fn from_whole(w: Whole) -> Self {
        let sound = |k: usize, i: &Inst| i.def > 0 && (k == 0 || i.def < k) && usable(&i.xf);
        let n = w.parts.len();
        let def = |(k, p): (usize, Part)| {
            let insts = p.insts.into_iter().filter(|i| i.def < n && sound(k, i)).collect();
            Arc::new(Def { name: p.name, component: p.component, model: p.model, insts, notes: p.notes, sections: p.sections.checked(), ..Def::default() })
        };
        let mut doc = Self {
            defs: w.parts.into_iter().enumerate().map(def).collect(),
            materials: Arc::new(w.materials),
            tags: Arc::new(w.tags.checked()),
            units: w.units,
            ..Self::default()
        };
        if doc.defs.is_empty() {
            doc.defs.push(Arc::default());
        }
        doc.check_out();
        doc
    }
    /// Lets dimensions and texts hold on to what is where they are, as if drawn there.
    /// Looking for that takes long in large files, so there is a limit to it.
    pub fn attach_notes(&mut self, mut effort: u64) {
        let weight: Vec<u64> = (0..self.defs.len()).fold(vec![], |mut w, d| {
            let (m, insts) = self.parts(d);
            let own = (m.edges().count() + m.faces().count()) as u64;
            // The scene comes first but refers to those after it.
            let inner = |w: &[u64]| insts.iter().fold(0u64, |s, i| s.saturating_add(w.get(i.def).copied().unwrap_or(0)));
            w.push(own.saturating_add(inner(&w)));
            w
        });
        let whole = self.insts.iter().fold(weight[0], |s, i| s.saturating_add(weight[i.def]));
        for def in 0..self.defs.len() {
            let mut notes = self.notes_of(def).to_vec();
            let cost = if def == 0 { whole } else { weight[def] } + 1;
            let mut any = false;
            for a in notes.iter_mut().flat_map(|n| n.anchors_mut()) {
                let Some(left) = effort.checked_sub(cost) else { break };
                effort = left;
                a.on = self.hold(def, a.p);
                any = true;
            }
            if any {
                if def == 0 {
                    self.notes = notes.clone();
                }
                Arc::make_mut(&mut self.defs[def]).notes = notes;
            }
        }
    }
    pub fn set_pages(&mut self, pages: Vec<Page>, last: Option<Page>) {
        self.pages = Arc::new(pages.into_iter().map(Page::checked).collect());
        self.last_view = last.map(|p| Arc::new(p.checked()));
    }

    /// Notes and section planes of a definition of another document, as they are to be here.
    pub(super) fn adopted(&self, from: &Self, def: usize) -> (Vec<Note>, Sections) {
        (from.notes_of(def).to_vec(), self.renumbered(from.sections_of(def)))
    }
    /// Gives everything in `from` the numbers its tags will have here, and adds those.
    /// New ones are as visible as they were, in folders of the same names.
    pub(super) fn adopt_tags(&mut self, from: &mut Self) {
        let used = from.used_tags();
        if used.is_empty() {
            return;
        }
        let known: Vec<u32> = self.tags.list.iter().map(|t| t.id).collect();
        let tags = Arc::make_mut(&mut self.tags);
        let new = tags.adopt(&from.tags, &used);
        for (old, id) in new.iter().filter(|(_, id)| !known.contains(id)) {
            let Some(Tag { visible, folder, .. }) = from.tags.get(*old).cloned() else { continue };
            let folder = from.tags.folders.iter().find(|f| f.id == folder).map_or(0, |f| {
                tags.folders.iter().find(|x| x.name == f.name).map(|x| x.id).unwrap_or_else(|| {
                    let id = tags.folders.iter().map(|f| f.id).max().unwrap_or(0) + 1;
                    tags.folders.push(Folder { id, ..f.clone() });
                    id
                })
            });
            tags.tag_mut(*id, |t| (t.visible, t.folder) = (visible, folder));
        }
        from.retag(|t| new.get(&t).copied().unwrap_or(0));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add_box, shift};
    use super::*;
    use crate::note::{Anchor, What};
    use crate::section::Section;
    use glam::{DVec3, dvec3};

    /// A tagged, locked component with a label and a section plane, twice.
    fn whole() -> Doc {
        let mut d = Doc::default();
        add_box(&mut d, 0.0);
        let label = Note::new(What::Label { at: Anchor::free(DVec3::ONE), off: DVec3::Z, text: "köşe".into(), leader: true });
        let plane = Section { id: 1, name: "A".into(), symbol: "A".into(), p: DVec3::ZERO, n: DVec3::X, hidden: 0, tag: 0 };
        let part = |name: &str, model, insts, notes| Part { name: name.into(), component: true, model, insts, notes, sections: Sections::default() };
        let mut tags = Tags::default();
        let (t, f) = (tags.add("Duvar"), tags.add_folder("Yapı"));
        tags.tag_mut(t, |t| (t.visible, t.folder) = (false, f));
        let at = |def, x| Inst { locked: true, tag: t, ..Inst::new(def, shift(x)) };
        let mut box_ = part("Kutu", d.model, vec![], vec![label.clone()]);
        box_.sections = Sections { list: vec![plane], active: Some(0) };
        let top = Note { what: What::Label { at: Anchor::free(dvec3(4.0, 1.0, 1.0)), off: DVec3::Z, text: "üst".into(), leader: true }, ..label };
        let scene = part("", Model::default(), vec![at(1, 0.0), at(1, 3.0), at(7, 0.0), at(0, 0.0)], vec![top]);
        // The second would contain itself.
        let parts = vec![scene, box_, part("Halka", Model::default(), vec![at(2, 1.0)], vec![])];
        let mut d = Doc::from_whole(Whole { parts, materials: Materials::default(), tags, units: None });
        d.attach_notes(1000);
        d
    }

    #[test]
    fn a_whole_document_is_sound_and_its_notes_hold_on() {
        let d = whole();
        assert_eq!(d.insts.len(), 2);
        let back = Doc::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!((back.insts.len(), back.notes.len(), back.tags.folders.len()), (2, 1, 1));
        let held = |d: &Doc, def: usize| d.notes_of(def)[0].anchors()[0].on.clone();
        assert!(held(&d, 0).is_some_and(|h| h.path == [1] && h.corners.len() == 1) && held(&d, 1).is_some_and(|h| h.path.is_empty()));
        let mut d = d;
        d.insts[1].xf = shift(5.0);
        d.relink();
        assert_eq!(d.notes[0].anchors()[0].p, dvec3(6.0, 1.0, 1.0));
    }

    #[test]
    fn it_comes_into_another_with_all_that_belongs_to_it() {
        let mut d = Doc::default();
        Arc::make_mut(&mut d.tags).add("Başka");
        d.add_section(DVec3::ZERO, DVec3::Z, "Kesit");
        d.bring_in(whole(), "Ev");
        d.bring_in(whole(), "Ev");
        assert_eq!(d.tags.list.iter().map(|t| (&t.name[..], t.visible, t.folder)).collect::<Vec<_>>(), [("Başka", true, 0), ("Duvar", false, 1)]);
        let house = d.inside(d.insts[1].def).to_vec();
        assert!(house.iter().all(|i| i.locked && i.tag == 2));
        let ids: Vec<u32> = (0..d.defs.len()).flat_map(|k| &d.sections_of(k).list).map(|s| s.id).collect();
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
        assert_eq!(ids.len(), 3);
        assert_eq!(d.notes_of(d.insts[0].def).len(), 1);
        assert!(Doc::from_json(&d.to_json().unwrap()).is_ok());
    }
}
