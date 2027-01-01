//! Commands for groups and components.

use super::App;
use super::grab::inst_edges;
use super::selection::Parts;
use super::tools::{move_tool, select};
use crate::doc::Inst;
use crate::render::Item;
use eframe::egui::Pos2;
use glam::DAffine3;
use std::collections::HashSet;

impl App {
    pub fn make_group(&mut self, component: bool) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if self.sel.is_empty() {
            self.note = self.t("Önce bir şey seç", "Select something first").into();
            return;
        }
        if p.faces.is_empty() && p.edges.is_empty() && p.insts.is_empty() {
            self.note = self.t("Kılavuz ve ölçüler tek başına gruplanamaz", "Guides and dimensions alone make no group").into();
            return;
        }
        let stem = if component { self.t("Bileşen", "Component") } else { self.t("Grup", "Group") };
        let new = self.edit_doc(|d| {
            let new = d.make_group(&p.faces, &p.edges, &p.insts, component, stem);
            new.into_iter().for_each(|i| d.notes_into(i, &p.notes));
            new
        });
        self.sel = new.map(|i| Item::Inst(i as u32)).into_iter().collect();
        self.set_tool(&select::INFO);
    }
    pub fn explode(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if self.unlocked(&p.insts).is_empty() {
            self.note_locked(&p.insts);
        } else {
            self.edit_doc(|d| d.explode(&p.insts));
            self.sel.clear();
        }
    }
    pub fn make_unique(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        self.edit_doc(|d| p.insts.iter().for_each(|&i| d.make_unique(i as usize)));
    }
    /// Whether a selected instance shares its definition with others.
    pub fn shared_selected(&self) -> bool {
        let of = |i: &u32| self.doc.insts.get(*i as usize).is_some_and(|x| self.doc.count(x.def) > 1);
        Parts::of(&self.sel).insts.iter().any(of)
    }
    /// Those of the instances that are not locked.
    pub fn unlocked(&self, which: &HashSet<u32>) -> HashSet<u32> {
        which.iter().copied().filter(|i| self.doc.insts.get(*i as usize).is_some_and(|i| !i.locked)).collect()
    }
    /// Says why nothing happened to them.
    pub fn note_locked(&mut self, which: &HashSet<u32>) {
        if self.unlocked(which).len() < which.len() {
            self.note = self.t("Kilitli: önce sağ tıkla ve kilidini aç", "Locked: right-click and unlock it first").into();
        }
    }
    pub fn any_locked(&self, locked: bool) -> bool {
        let is = |i: &u32| self.doc.insts.get(*i as usize).is_some_and(|i| i.locked == locked);
        Parts::of(&self.sel).insts.iter().any(is)
    }
    pub fn lock_selected(&mut self, locked: bool) {
        self.cancel();
        let p = Parts::of(&self.sel);
        self.edit_doc(|d| d.lock_insts(&p.insts, locked));
    }
    pub fn open_group(&mut self, i: u32) {
        self.cancel();
        if self.doc.insts.get(i as usize).is_some_and(|i| i.locked) {
            self.note_locked(&HashSet::from([i]));
            return;
        }
        self.doc.enter(i as usize);
        self.reframe();
        self.set_tool(&select::INFO);
    }
    pub fn exit_group(&mut self) -> bool {
        self.cancel();
        let left = self.doc.exit();
        if left {
            self.reframe();
        }
        left
    }
    /// Starts putting down another instance of a component.
    pub fn place(&mut self, def: usize) {
        let ghost = inst_edges(&self.doc, &Inst::new(def, DAffine3::IDENTITY));
        self.start_tool(&move_tool::INFO, Box::new(move_tool::Move::placing(def, ghost)));
    }
    /// Explains why a tool did nothing on a closed group.
    pub fn hint_locked(&mut self, pos: Pos2) {
        if matches!(self.surface_at(pos), Some(Item::Inst(_))) {
            let text = self.t(
                "Bu bir grup: içini düzenlemek için Seç aracıyla çift tıkla",
                "This is a group: double-click it with Select to edit inside",
            );
            self.note = text.into();
        }
    }
}
