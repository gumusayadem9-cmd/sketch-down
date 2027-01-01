//! Tags, units and axes: commands of the panels and dialogs about them.

use super::App;
use super::selection::{Parts, Pick};
use super::tools::select;
use crate::render::Item;
use crate::tags::Tags;
use crate::units::Units;
use eframe::egui::Modifiers;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// State of the lists.
#[derive(Default)]
pub struct Order {
    /// What is being renamed, and the text so far.
    pub naming: Option<(Naming, String)>,
    /// Unfolded rows of the outliner.
    pub open: HashSet<Vec<usize>>,
}

#[derive(Clone, PartialEq)]
pub enum Naming {
    Tag(u32),
    Folder(u32),
    /// A group or component, by the way there.
    Inst(Vec<usize>),
}

impl App {
    /// For this document, and for new ones.
    pub fn set_units(&mut self, u: Units) {
        if u != self.unit {
            self.unit = u;
            self.settings.unit = u;
            self.unsaved_change();
        }
    }
    /// Scales everything that is being edited.
    pub fn resize_all(&mut self, k: f64) {
        self.cancel();
        let before = self.doc.clone();
        if !self.doc.rescale(k) {
            self.note = self.t("Bu kadar büyütülemez ya da küçültülemez", "Cannot be scaled by that much").into();
            return;
        }
        self.sel.clear();
        self.commit(before);
        if self.doc.depth() == 0 {
            self.fit();
        }
    }
    /// The colours to show things in instead of their own.
    pub fn tag_colors(&self) -> Option<HashMap<u32, [u8; 3]>> {
        self.color_by_tag.then(|| self.doc.tags.list.iter().map(|t| (t.id, t.color)).collect())
    }

    // ---- tags ------------------------------------------------------------------------

    /// Nothing stays selected that is not to be seen.
    pub fn drop_unseen(&mut self) {
        let seen = self.everything();
        self.sel.retain(|i| seen.contains(i));
    }
    /// Changes the tags as one step.
    pub fn edit_tags(&mut self, f: impl FnOnce(&mut Tags)) {
        self.cancel();
        self.edit_doc(|d| f(Arc::make_mut(&mut d.tags)));
        self.drop_unseen();
    }
    pub fn add_tag(&mut self) {
        let stem = self.t("Etiket", "Tag");
        self.edit_tags(|t| _ = t.add(stem));
        let name = self.doc.tags.list.last().map(|t| (Naming::Tag(t.id), t.name.clone()));
        self.order.naming = name;
    }
    pub fn add_tag_folder(&mut self) {
        let stem = self.t("Klasör", "Folder");
        self.edit_tags(|t| _ = t.add_folder(stem));
        let name = self.doc.tags.folders.last().map(|f| (Naming::Folder(f.id), f.name.clone()));
        self.order.naming = name;
    }
    pub fn remove_tag(&mut self, id: u32) {
        self.cancel();
        self.edit_doc(|d| d.remove_tag(id));
        self.color_by_tag &= !self.doc.tags.list.is_empty();
    }
    /// Without a step to undo, because a colour is mixed in many small ones.
    pub fn colour_tag(&mut self, id: u32, c: [u8; 3]) {
        Arc::make_mut(&mut self.doc.tags).tag_mut(id, |t| t.color = c);
        self.unsaved_change();
        (self.stale, self.stale_rest) = (self.stale || self.color_by_tag, self.stale_rest || self.color_by_tag);
    }
    pub fn show_by_tag(&mut self, on: bool) {
        self.color_by_tag = on;
        (self.stale, self.stale_rest) = (true, true);
    }
    /// The tag that everything selected has; `Some(None)` when there are several.
    pub fn tag_selected(&self) -> Option<Option<u32>> {
        let d = &self.doc;
        let mut all = self.sel.iter().filter_map(|i| match *i {
            Item::Edge(e) => d.model.edge(e).map(|e| e.tag),
            Item::Face(f) => d.model.face(f).map(|f| f.tag),
            Item::Inst(i) => d.insts.get(i as usize).map(|i| i.tag),
            Item::Note(i) => d.notes.get(i as usize).map(|n| n.tag),
            Item::Section(i) => d.sections.list.get(i as usize).map(|s| s.tag),
            Item::Outside => None,
        });
        let first = all.next()?;
        Some(all.all(|t| t == first).then_some(first))
    }
    pub fn tag_selection(&mut self, tag: u32) {
        self.cancel();
        if self.tag_selected().is_some_and(|t| t != Some(tag)) {
            let p = Parts::of(&self.sel);
            self.edit_doc(|d| d.set_tag(&p, tag));
            self.drop_unseen();
        }
    }
    /// A new tag for the selection.
    pub fn tag_anew(&mut self) {
        self.cancel();
        let (stem, p) = (self.t("Etiket", "Tag"), Parts::of(&self.sel));
        self.edit_doc(|d| {
            let id = Arc::make_mut(&mut d.tags).add(stem);
            d.set_tag(&p, id);
        });
    }
    /// What has the tag in the group being edited.
    pub fn select_tagged(&mut self, tag: u32) {
        let (d, mut all) = (&self.doc, self.everything());
        all.retain(|i| match *i {
            Item::Edge(e) => d.model.edge(e).is_some_and(|e| e.tag == tag),
            Item::Face(f) => d.model.face(f).is_some_and(|f| f.tag == tag),
            Item::Inst(i) => d.insts.get(i as usize).is_some_and(|i| i.tag == tag),
            Item::Note(i) => d.notes.get(i as usize).is_some_and(|n| n.tag == tag),
            Item::Section(i) => d.sections.list.get(i as usize).is_some_and(|s| s.tag == tag),
            Item::Outside => false,
        });
        if all.is_empty() {
            self.note = self.t("Burada bu etiketten bir şey yok", "Nothing here has this tag").into();
        }
        self.set_tool(&select::INFO);
        self.pick(all, Pick::Replace);
    }

    // ---- the tree of groups -----------------------------------------------------------------

    pub fn rename(&mut self, what: &Naming, name: String) {
        match what {
            Naming::Tag(id) => self.edit_tags(|t| t.tag_mut(*id, |t| t.name = name)),
            Naming::Folder(id) => self.edit_tags(|t| t.folder_mut(*id, |f| f.name = name)),
            Naming::Inst(path) => self.edit_at(path, |d, i| {
                // Copies of a group have names of their own.
                let i = i as usize;
                if !d.is_component(d.insts[i].def) {
                    d.make_unique(i);
                }
                d.rename(d.insts[i].def, name);
            }),
        }
    }
    /// Changes an instance anywhere in the tree as one step. The selection stays.
    fn edit_at(&mut self, path: &[usize], f: impl FnOnce(&mut crate::doc::Doc, u32)) {
        self.cancel();
        let sel = self.sel.clone();
        self.edit_doc(|d| d.edit_at(path, f));
        self.sel = sel;
        self.drop_unseen();
    }
    pub fn hide_at(&mut self, path: &[usize], hide: bool) {
        self.edit_at(path, |d, i| {
            let stamp = if hide { d.last_hidden().saturating_add(1) } else { 0 };
            d.hide_insts(&HashSet::from([i]), stamp);
        });
    }
    pub fn lock_at(&mut self, path: &[usize], locked: bool) {
        self.edit_at(path, |d, i| d.lock_insts(&HashSet::from([i]), locked));
    }
    /// Starts editing the group at the end of the path.
    pub fn open_path(&mut self, path: &[usize]) -> bool {
        if self.doc.locked_at(path) {
            self.note = self.t("Kilitli: önce kilidini aç", "Locked: unlock it first").into();
            return false;
        }
        if self.doc.path() == path {
            return true;
        }
        self.cancel();
        let there = self.doc.go(path) == path;
        self.reframe();
        self.set_tool(&select::INFO);
        there
    }
    /// Selects a group anywhere in the tree, opening what it is in.
    pub fn select_at(&mut self, path: &[usize], mods: Modifiers) {
        let Some((&last, way)) = path.split_last() else { return };
        let how = if way == self.doc.path() { Pick::of(mods) } else { Pick::Replace };
        if self.open_path(way) {
            self.set_tool(&select::INFO);
            self.pick(HashSet::from([Item::Inst(last as u32)]), how);
        }
    }
    /// Moves a group into another one, or out of all with an empty path.
    pub fn move_into(&mut self, from: &[usize], to: &[usize]) {
        if from.split_last().is_none_or(|(_, way)| way == to) || from == to {
            return;
        }
        self.cancel();
        let before = self.doc.clone();
        match self.doc.reparent(from, to) {
            Some(i) => {
                self.commit(before);
                self.order.open.clear();
                self.reframe();
                self.sel = HashSet::from([Item::Inst(i)]);
                self.stale = true;
            }
            None => self.note = self.t("Oraya taşınamaz: kilitli ya da kendi içinde", "Cannot go there: locked, or inside itself").into(),
        }
    }
}
