//! What is selected, and commands acting on it.

use super::App;
use super::tools::select;
use crate::render::Item;
use std::collections::HashSet;

/// Selected items by kind.
#[derive(Default)]
pub struct Parts {
    pub faces: HashSet<u32>,
    pub edges: HashSet<u32>,
    pub insts: HashSet<u32>,
}

impl Parts {
    pub fn of<'a>(items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut p = Self::default();
        for i in items {
            match *i {
                Item::Face(f) => p.faces.insert(f),
                Item::Edge(e) => p.edges.insert(e),
                Item::Inst(i) => p.insts.insert(i),
                Item::Outside => false,
            };
        }
        p
    }
}

impl App {
    pub fn selected_faces(&self) -> Vec<u32> {
        self.sel.iter().filter_map(|i| if let Item::Face(f) = i { Some(*f) } else { None }).collect()
    }
    /// The instance that is the whole selection.
    pub fn sole_inst(&self) -> Option<u32> {
        let mut s = self.sel.iter();
        if let (Some(Item::Inst(i)), None) = (s.next(), s.next()) { Some(*i) } else { None }
    }
    pub fn item_verts(&self, items: &HashSet<Item>) -> HashSet<u32> {
        let mut v = HashSet::new();
        for i in items {
            match *i {
                Item::Edge(e) => v.extend(self.doc.model.edge(e).map(|e| [e.a, e.b]).into_iter().flatten()),
                Item::Face(f) => v.extend(self.doc.model.face(f).into_iter().flat_map(|f| f.loops.iter().flatten())),
                Item::Inst(_) | Item::Outside => {}
            }
        }
        v
    }
    pub fn select_connected(&mut self) {
        let v = self.doc.model.connected(&self.item_verts(&self.sel));
        self.sel.extend(self.doc.model.edges().filter(|(_, e)| v.contains(&e.a)).map(|(i, _)| Item::Edge(i)));
        self.sel.extend(self.doc.model.faces().filter(|(_, f)| v.contains(&f.loops[0][0])).map(|(i, _)| Item::Face(i)));
        self.stale = true;
    }
    pub fn select_all(&mut self) {
        self.set_tool(&select::INFO);
        let m = &self.doc.model;
        self.sel = m.edges().map(|x| Item::Edge(x.0)).chain(m.faces().map(|x| Item::Face(x.0))).collect();
        self.sel.extend((0..self.doc.insts.len() as u32).map(Item::Inst));
        self.stale = true;
    }
    pub fn delete(&mut self) {
        self.cancel();
        let p = Parts::of(&std::mem::take(&mut self.sel));
        if p.faces.is_empty() && p.edges.is_empty() && p.insts.is_empty() {
            return;
        }
        self.edit_doc(|d| {
            d.model.erase_faces(p.faces);
            d.model.erase_edges(&p.edges);
            d.remove_insts(&p.insts);
        });
    }
    pub fn reverse(&mut self) {
        let fs = self.selected_faces();
        if !fs.is_empty() {
            self.edit(|m| fs.iter().for_each(|&f| m.reverse(f)));
        }
    }
}
