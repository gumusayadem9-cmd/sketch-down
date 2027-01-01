//! What is selected, and commands acting on it.

use super::App;
use super::tools::select;
use crate::doc::Inst;
pub use crate::doc::Parts;
use crate::model::{Edge, Face};
use crate::render::Item;
use crate::section::Section;
use eframe::egui::{Modifiers, Pos2, Response};
use std::collections::{HashMap, HashSet};

impl Parts {
    /// Nothing but section planes at most, which stay in the group they are in.
    pub fn no_geometry(&self) -> bool {
        self.faces.is_empty() && self.edges.is_empty() && self.insts.is_empty()
    }
    pub fn of<'a>(items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut p = Self::default();
        for i in items {
            match *i {
                Item::Face(f) => p.faces.insert(f),
                Item::Edge(e) => p.edges.insert(e),
                Item::Inst(i) => p.insts.insert(i),
                Item::Note(i) => p.notes.insert(i),
                Item::Section(i) => p.sections.insert(i),
                Item::Outside => false,
            };
        }
        p
    }
}

/// Smooth surfaces and which of them each face belongs to.
#[derive(Default)]
pub struct Surfaces {
    all: Vec<Vec<u32>>,
    of: HashMap<u32, usize>,
}

/// What picking something does to the selection.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    Replace,
    Add,
    Toggle,
    Subtract,
}

impl Pick {
    pub fn of(m: Modifiers) -> Self {
        match (m.command, m.shift) {
            (true, true) => Self::Subtract,
            (true, false) => Self::Add,
            (false, true) => Self::Toggle,
            _ => Self::Replace,
        }
    }
    /// Shown next to the pointer.
    pub fn sign(self) -> &'static str {
        ["", "+", "±", "−"][self as usize]
    }
}

impl App {
    // ---- entities -------------------------------------------------------------------

    pub fn sees_edge(&self, e: &Edge) -> bool {
        (self.show_hidden || e.visible()) && self.doc.tags.shows(e.tag)
    }
    pub fn sees_face(&self, f: &Face) -> bool {
        (self.show_hidden || f.hidden == 0) && self.doc.tags.shows(f.tag)
    }
    pub fn sees_inst(&self, i: &Inst) -> bool {
        (self.show_hidden || i.hidden == 0) && self.doc.tags.shows(i.tag)
    }
    pub fn sees_section(&self, s: &Section) -> bool {
        self.look.sections.planes && (self.show_hidden || s.hidden == 0) && self.doc.tags.shows(s.tag)
    }
    /// Everything that goes with an item: the rest of its curve, or of its smooth surface
    /// with the soft edges inside. Showing hidden geometry takes surfaces apart.
    pub fn unit(&self, i: Item) -> HashSet<Item> {
        let m = &self.doc.model;
        match i {
            Item::Edge(e) => {
                let whole = m.curve_of(e).into_iter().filter(|e| m.edge(*e).is_some_and(|e| self.sees_edge(e)));
                whole.map(Item::Edge).chain([i]).collect()
            }
            Item::Face(f) if !self.show_hidden => {
                let s = self.units.get_or_init(|| {
                    let all = m.surfaces();
                    let of = all.iter().enumerate().flat_map(|(k, l)| l.iter().map(move |f| (*f, k))).collect();
                    Surfaces { all, of }
                });
                let Some(faces) = s.of.get(&f).map(|k| &s.all[*k]) else { return HashSet::from([i]) };
                let faces: HashSet<u32> =
                    faces.iter().copied().filter(|f| m.face(*f).is_some_and(|f| self.sees_face(f))).collect();
                m.seams(&faces).into_iter().map(Item::Edge).chain(faces.into_iter().map(Item::Face)).collect()
            }
            _ => HashSet::from([i]),
        }
    }
    /// The whole entity under the pointer; empty over nothing.
    pub fn unit_at(&self, pos: Pos2) -> HashSet<Item> {
        self.item_at(pos).map(|i| self.unit(i)).unwrap_or_default()
    }

    // ---- selecting ------------------------------------------------------------------

    pub fn pick(&mut self, items: HashSet<Item>, how: Pick) {
        match how {
            Pick::Replace => self.sel = items,
            Pick::Add => self.sel.extend(items),
            Pick::Subtract => self.sel.retain(|i| !items.contains(i)),
            // Entities are only ever selected whole, so toggling their parts toggles them.
            Pick::Toggle => self.sel = self.sel.symmetric_difference(&items).copied().collect(),
        }
        self.stale = true;
    }
    pub fn select_none(&mut self) {
        self.sel.clear();
        self.stale = true;
    }
    pub fn everything(&self) -> HashSet<Item> {
        let m = &self.doc.model;
        // Soft edges belong to their surfaces, seen or not.
        let edges = m.edges().filter(|(_, e)| (self.show_hidden || e.hidden == 0) && self.doc.tags.shows(e.tag)).map(|x| Item::Edge(x.0));
        let faces = m.faces().filter(|(_, f)| self.sees_face(f)).map(|x| Item::Face(x.0));
        let insts = self.doc.insts.iter().enumerate().filter(|(_, i)| self.sees_inst(i));
        let notes = self.doc.notes.iter().enumerate().filter(|(_, n)| self.sees_note(n)).map(|x| Item::Note(x.0 as u32));
        let planes = self.doc.sections.list.iter().enumerate().filter(|(_, s)| self.sees_section(s));
        let planes = planes.map(|x| Item::Section(x.0 as u32));
        edges.chain(faces).chain(insts.map(|x| Item::Inst(x.0 as u32))).chain(notes).chain(planes).collect()
    }
    pub fn invert_selection(&mut self) {
        self.set_tool(&select::INFO);
        self.pick(self.everything(), Pick::Toggle);
    }
    /// A right click selects what it is on, unless that is selected already.
    pub fn pick_for_menu(&mut self, r: &Response) {
        if r.secondary_clicked()
            && !self.tool().busy()
            && let Some(pos) = r.interact_pointer_pos()
            && let Some(i) = self.item_at(pos)
            && !self.sel.contains(&i)
        {
            self.pick(self.unit(i), Pick::Replace);
        }
    }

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
                Item::Inst(_) | Item::Note(_) | Item::Section(_) | Item::Outside => {}
            }
        }
        v
    }
    /// Everything joined to the given items.
    pub fn connected(&self, items: &HashSet<Item>) -> HashSet<Item> {
        let m = &self.doc.model;
        let v = m.connected(&self.item_verts(items));
        let mut all = self.everything();
        all.retain(|i| match *i {
            Item::Edge(e) => m.edge(e).is_some_and(|e| v.contains(&e.a)),
            Item::Face(f) => m.face(f).is_some_and(|f| v.contains(&f.loops[0][0])),
            _ => items.contains(i),
        });
        all
    }
    pub fn select_connected(&mut self) {
        self.pick(self.connected(&self.sel), Pick::Add);
    }
    pub fn select_all(&mut self) {
        self.set_tool(&select::INFO);
        self.pick(self.everything(), Pick::Replace);
    }
    pub fn delete(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if p.faces.is_empty() && p.edges.is_empty() && self.unlocked(&p.insts).is_empty() && p.notes.is_empty() && p.sections.is_empty() {
            self.note_locked(&p.insts);
            return;
        }
        self.sel.clear();
        self.edit_doc(|d| {
            d.model.erase_faces(p.faces);
            d.model.erase_edges(&p.edges);
            d.remove_insts(&p.insts);
            d.remove_notes(&p.notes);
            d.remove_sections(&p.sections);
        });
    }
    pub fn reverse(&mut self) {
        let fs = self.selected_faces();
        if !fs.is_empty() {
            self.edit(|m| fs.iter().for_each(|&f| m.reverse(f)));
        }
    }
}
