//! Rubbing out edges and instances; with modifiers, hiding or softening them instead.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Parts;
use crate::render::Item;
use eframe::egui::{Key, Modifiers, Painter, Pos2, vec2};
use std::collections::HashSet;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Silgi",
    en: "Eraser",
    key: Some(Key::E),
    icon: |i| {
        i.fill(&[(4., 14.), (13., 5.), (20., 12.), (11., 21.)]);
        i.line(&[(8.5, 9.5), (15.5, 16.5)]);
    },
    make: || Box::new(Erase::default()),
};

#[derive(Default)]
struct Erase {
    /// Where the current stroke has got to.
    at: Option<Pos2>,
    /// What it went over.
    marked: HashSet<Item>,
    /// Hidden geometry is shown only because Alt is held.
    peeking: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Erase,
    Hide,
    Soften,
    /// Unsoften and unhide.
    Restore,
}

impl Way {
    fn of(m: Modifiers) -> Self {
        match (m.command, m.shift, m.alt) {
            (_, _, true) | (true, true, _) => Self::Restore,
            (true, false, _) => Self::Soften,
            (false, true, _) => Self::Hide,
            _ => Self::Erase,
        }
    }
}

impl Erase {
    fn rub(&mut self, app: &App, to: Pos2) {
        let from = self.at.replace(to).unwrap_or(to);
        // Fast strokes must not jump over anything.
        let n = (from.distance(to) / 5.0).ceil().clamp(1.0, 24.0) as usize;
        for i in 1..=n {
            let hit = app.rubbed_at(from.lerp(to, i as f32 / n as f32));
            if let Some(i) = hit.filter(|i| !self.marked.contains(i)) {
                self.marked.extend(app.unit(i));
            }
        }
    }
    fn peek(&mut self, app: &mut App, on: bool) {
        if on && !app.show_hidden || !on && self.peeking {
            self.peeking = on;
            app.set_show_hidden(on);
        }
    }
}

fn apply(app: &mut App, items: &HashSet<Item>, way: Way) {
    let p = Parts::of(items);
    let some = |app: &App, f: fn(&crate::model::Edge) -> bool| {
        p.edges.iter().any(|e| app.doc.model.edge(*e).is_some_and(f))
    };
    match way {
        Way::Erase => app.edit_doc(|d| {
            d.model.erase_edges(&p.edges);
            d.remove_insts(&p.insts);
            d.remove_notes(&p.notes);
        }),
        Way::Hide => app.hide(items),
        Way::Soften if some(app, |e| !e.soft) => app.edit(|m| m.soften(p.edges, true)),
        Way::Restore if some(app, |e| e.soft) || app.any_hidden(items) => app.edit_doc(|d| {
            d.model.hide_edges(p.edges.iter().copied(), 0);
            d.model.soften(p.edges, false);
            d.hide_insts(&p.insts, 0);
            d.hide_notes(&p.notes, 0);
        }),
        _ => {}
    }
    if way == Way::Erase {
        // Numbers of the remaining instances have changed.
        app.sel.clear();
    }
}

impl Tool for Erase {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Silinecek kenarların üzerinden geç · Shift: gizle · Ctrl: yumuşat · Alt: geri göster ve sertleştir",
            "Drag over edges to erase them · Shift: hide · Ctrl: soften · Alt: unhide and unsoften",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.marked.clear();
        self.at = None;
        self.rub(app, e.pos);
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if self.at.is_some() {
            self.rub(app, e.pos);
        } else {
            self.peek(app, e.mods.alt);
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        let marked = std::mem::take(&mut self.marked);
        if self.at.take().is_some() && !marked.is_empty() {
            apply(app, &marked, Way::of(e.mods));
        }
    }
    fn cancel(&mut self, app: &mut App) {
        (self.at, self.marked) = (None, HashSet::new());
        self.peek(app, false);
    }
    fn busy(&self) -> bool {
        self.at.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if self.at.is_some() {
            app.tint_unit(p, &self.marked);
        } else if let Some(i) = app.rubbed_at(e.pos) {
            app.tint_unit(p, &app.unit(i));
        }
        let text = match Way::of(e.mods) {
            Way::Erase => return,
            Way::Hide => app.t("Gizle", "Hide"),
            Way::Soften => app.t("Yumuşat", "Soften"),
            Way::Restore => app.t("Göster / sertleştir", "Unhide / unsoften"),
        };
        app.label(p, e.pos + vec2(14.0, 10.0), text);
    }
}
