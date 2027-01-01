//! Hiding, softening, and showing what is hidden.

use super::App;
use super::selection::{Parts, Pick};
use crate::render::Item;
use std::collections::HashSet;

impl App {
    /// Hides items as one step that "Unhide last" takes back.
    pub fn hide(&mut self, items: &HashSet<Item>) {
        let p = Parts::of(items);
        if items.is_empty() {
            return;
        }
        self.edit_doc(|d| {
            let stamp = d.last_hidden().saturating_add(1);
            d.model.hide_edges(p.edges, stamp);
            d.model.hide_faces(p.faces, stamp);
            d.hide_insts(&p.insts, stamp);
            d.hide_notes(&p.notes, stamp);
            d.hide_sections(&p.sections, stamp);
        });
        if !self.show_hidden {
            self.sel.retain(|i| !items.contains(i));
        }
    }
    pub fn hide_selected(&mut self) {
        self.cancel();
        let sel = self.sel.clone();
        self.hide(&sel);
    }
    pub fn unhide(&mut self, items: &HashSet<Item>) {
        let p = Parts::of(items);
        self.edit_doc(|d| {
            d.model.hide_edges(p.edges, 0);
            d.model.hide_faces(p.faces, 0);
            d.hide_insts(&p.insts, 0);
            d.hide_notes(&p.notes, 0);
            d.hide_sections(&p.sections, 0);
        });
    }
    /// Whether some of the items are hidden.
    pub fn any_hidden(&self, items: &HashSet<Item>) -> bool {
        items.iter().any(|i| match *i {
            Item::Edge(e) => self.doc.model.edge(e).is_some_and(|e| e.hidden > 0),
            Item::Face(f) => self.doc.model.face(f).is_some_and(|f| f.hidden > 0),
            Item::Inst(i) => self.doc.insts.get(i as usize).is_some_and(|i| i.hidden > 0),
            Item::Note(i) => self.doc.notes.get(i as usize).is_some_and(|n| n.hidden > 0),
            Item::Section(i) => self.doc.sections.list.get(i as usize).is_some_and(|s| s.hidden > 0),
            Item::Outside => false,
        })
    }
    pub fn unhide_selected(&mut self) {
        self.cancel();
        if self.any_hidden(&self.sel) {
            self.unhide(&self.sel.clone());
        }
    }
    /// Brings back what was hidden last, or everything, and selects it.
    pub fn unhide_group(&mut self, all: bool) {
        self.cancel();
        let last = self.doc.last_hidden();
        if last == 0 {
            return;
        }
        let since = if all { 1 } else { last };
        let (m, insts) = (&self.doc.model, &self.doc.insts);
        let mut back: HashSet<Item> = HashSet::new();
        back.extend(m.edges().filter(|(_, e)| e.hidden >= since).map(|x| Item::Edge(x.0)));
        back.extend(m.faces().filter(|(_, f)| f.hidden >= since).map(|x| Item::Face(x.0)));
        back.extend(insts.iter().enumerate().filter(|(_, i)| i.hidden >= since).map(|x| Item::Inst(x.0 as u32)));
        back.extend(self.doc.notes.iter().enumerate().filter(|(_, n)| n.hidden >= since).map(|x| Item::Note(x.0 as u32)));
        let planes = self.doc.sections.list.iter().enumerate().filter(|(_, s)| s.hidden >= since);
        back.extend(planes.map(|x| Item::Section(x.0 as u32)));
        self.edit_doc(|d| d.unhide_since(since));
        self.pick(back, Pick::Replace);
    }
    pub fn set_show_hidden(&mut self, on: bool) {
        if self.show_hidden == on {
            return;
        }
        self.show_hidden = on;
        if !on {
            let m = &self.doc.model;
            let gone = self.sel.iter().copied().filter(|i| match *i {
                Item::Edge(e) => m.edge(e).is_none_or(|e| e.hidden > 0),
                Item::Face(f) => m.face(f).is_none_or(|f| f.hidden > 0),
                Item::Inst(i) => self.doc.insts.get(i as usize).is_none_or(|i| i.hidden > 0),
                Item::Note(i) => self.doc.notes.get(i as usize).is_none_or(|n| n.hidden > 0),
                Item::Section(i) => self.doc.sections.list.get(i as usize).is_none_or(|s| s.hidden > 0),
                Item::Outside => true,
            });
            let gone: HashSet<Item> = gone.collect();
            self.sel.retain(|i| !gone.contains(i));
        }
        self.stale = true;
        self.stale_rest = true;
    }

    /// Edges that softening the selection is about: those selected and those between selected faces.
    fn soft_targets(&self) -> HashSet<u32> {
        let mut p = Parts::of(&self.sel);
        let m = &self.doc.model;
        let mut seen = HashSet::new();
        p.edges.extend(p.faces.iter().flat_map(|&f| m.edges_of_face(f)).filter(|e| !seen.insert(*e)));
        p.edges
    }
    pub fn can_soften(&self, soft: bool) -> bool {
        self.soft_targets().iter().any(|e| self.doc.model.edge(*e).is_some_and(|e| e.soft != soft))
    }
    pub fn soften_selected(&mut self, soft: bool) {
        self.cancel();
        if self.can_soften(soft) {
            let edges = self.soft_targets();
            self.edit(|m| m.soften(edges, soft));
        }
    }
}
