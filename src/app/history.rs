//! Changing the document, with undo and redo.

use super::App;
use crate::doc::Doc;
use crate::model::Model;
use crate::render::Item;

/// A change that comes in many small ones, like typing a name, and is one step to undo.
#[derive(Clone, Copy, PartialEq)]
pub enum Ongoing {
    /// Of a definition.
    Name(usize),
    TagColour(u32),
    /// Placing a section plane, and naming it.
    NewPlane(usize),
}

const UNDO_BYTES: usize = 256 << 20;

impl App {
    /// Records a change that has already been made; `before` is the state to go back to.
    pub fn commit(&mut self, mut before: Doc) {
        self.ongoing = None;
        before.model.forget();
        self.undo.push(before);
        self.doc.relink();
        self.doc.model.group_curves();
        self.infer.release_down();
        self.redo.clear();
        self.retypable = false;
        let (mut total, mut next) = (0, &self.doc);
        let keep = self.undo.iter().rev().take_while(|m| {
            total += m.bytes_beside(next);
            next = m;
            total <= UNDO_BYTES
        });
        let drop = self.undo.len() - keep.count().max(1);
        self.undo.drain(..drop);
        self.unsaved_change();
        self.touch();
    }
    /// One undoable change of the active model.
    pub fn edit(&mut self, f: impl FnOnce(&mut Model)) {
        self.edit_doc(|d| f(&mut d.model));
    }
    pub fn edit_doc<T>(&mut self, f: impl FnOnce(&mut Doc) -> T) -> T {
        let before = self.doc.clone();
        let r = f(&mut self.doc);
        self.commit(before);
        r
    }
    /// Goes on with a change, or begins it. Any other step, or `ongoing = None`, ends it.
    pub fn edit_on(&mut self, what: Ongoing, f: impl FnOnce(&mut Doc)) {
        if self.ongoing != Some(what) {
            self.edit_doc(f);
            self.ongoing = Some(what);
            return;
        }
        f(&mut self.doc);
        self.unsaved_change();
        self.touch();
    }
    /// Discards a live preview.
    pub fn restore(&mut self, base: Doc) {
        self.doc = base;
        self.touch();
    }
    /// Something in the document changed: redraw, and drop what no longer exists from the selection.
    pub fn touch(&mut self) {
        let (m, n) = (&self.doc.model, self.doc.insts.len());
        self.sel.retain(|i| match i {
            Item::Inst(i) => (*i as usize) < n,
            Item::Note(i) => (*i as usize) < self.doc.notes.len(),
            Item::Section(i) => (*i as usize) < self.doc.sections.list.len(),
            Item::Outside => false,
            Item::Edge(e) => m.edge(*e).is_some(),
            Item::Face(f) => m.face(*f).is_some(),
        });
        self.doc.model.ink = self.current_tag();
        self.stale = true;
        self.stale_rest = true;
        self.inspector.iter_mut().for_each(|i| i.stale = true);
    }
    /// Cheaper than `touch` for live previews that change the active model only.
    pub fn touch_model(&mut self) {
        self.stale = true;
        // Other copies of the component follow live.
        self.stale_rest |= self.doc.edits_elsewhere();
        self.inspector.iter_mut().for_each(|i| i.stale = true);
    }
    /// Another definition became active, so item numbers mean something else.
    pub fn reframe(&mut self) {
        self.sel.clear();
        self.touch();
        self.rebuild();
    }
    pub fn step(&mut self, back: bool) {
        self.cancel();
        self.ongoing = None;
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(m) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, m));
            self.unsaved_change();
            self.reframe();
        }
    }
    /// Abandons whatever is in progress.
    pub fn cancel(&mut self) {
        self.with_tool(|t, app| t.cancel(app));
        self.typed.clear();
        self.lock = None;
        self.infer.forget();
        self.retypable = false;
    }
    /// Called by a tool right after committing an operation whose value may still be
    /// retyped. Any other change, undo, tool switch or file action withdraws the offer.
    pub fn offer_retype(&mut self) {
        self.retypable = true;
    }
    /// Repeats the last operation with another value, as the same undo step.
    pub fn retype(&mut self, text: &str) -> bool {
        if !std::mem::take(&mut self.retypable) {
            return false;
        }
        // Its undo entry is the document it started from; repeating it commits that entry anew.
        let Some(before) = self.undo.pop() else { return false };
        let (now, sel) = (std::mem::replace(&mut self.doc, before.clone()), self.sel.clone());
        if self.with_tool(|t, app| t.retyped(app, text)) && self.retypable {
            return true;
        }
        self.undo.push(before);
        self.doc = now;
        self.touch();
        self.sel = sel;
        self.retypable = true;
        false
    }
    /// Forgets a half-typed measurement and the last message, as every click does.
    pub fn clear_input(&mut self) {
        self.typed.clear();
        self.note.clear();
    }
}
