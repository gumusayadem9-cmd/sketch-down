//! Commands for groups and components.

use super::App;
use super::grab::inst_edges;
use super::selection::Parts;
use super::tools::{move_tool, select};
use crate::doc::Inst;
use crate::render::Item;
use eframe::egui::Pos2;
use glam::DAffine3;

impl App {
    pub fn make_group(&mut self, component: bool) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if p.no_geometry() {
            self.note = self.t("Önce bir şey seç", "Select something first").into();
            return;
        }
        let stem = if component { self.t("Bileşen", "Component") } else { self.t("Grup", "Group") };
        let new = self.edit_doc(|d| d.make_group(&p.faces, &p.edges, &p.insts, component, stem));
        self.sel = new.map(|i| Item::Inst(i as u32)).into_iter().collect();
        self.set_tool(&select::INFO);
    }
    pub fn explode(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if !p.insts.is_empty() {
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
    pub fn open_group(&mut self, i: u32) {
        self.cancel();
        let def = self.doc.insts.get(i as usize).map(|x| x.def);
        self.doc.enter(i as usize);
        def.into_iter().for_each(|d| self.follow_inspection(d));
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
