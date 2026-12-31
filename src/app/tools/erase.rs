//! Rubbing out edges and instances.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Parts;
use crate::doc::Doc;
use crate::render::Item;
use eframe::egui::{Key, Painter, Pos2};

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
    /// The document before this stroke.
    base: Option<Doc>,
}

fn rub(app: &mut App, pos: Pos2) {
    if let Some(i) = app.edge_at(pos).filter(|i| *i != Item::Outside) {
        let p = Parts::of([&i]);
        app.doc.model.erase_edges(&p.edges);
        app.doc.remove_insts(&p.insts);
        app.sel.clear();
        app.touch();
        // Picking must see the change immediately.
        app.rebuild();
    }
}

impl Tool for Erase {
    fn hint(&self) -> (&'static str, &'static str) {
        ("Silinecek kenarların üzerinden geç", "Drag over edges to erase them")
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.base = Some(app.doc.clone());
        rub(app, e.pos);
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if self.base.is_some() {
            rub(app, e.pos);
        }
    }
    fn release(&mut self, app: &mut App, _: &Pointer) {
        let size = |d: &Doc| (d.insts.len(), d.model.edges().count());
        if let Some(base) = self.base.take()
            && size(&base) != size(&app.doc)
        {
            app.commit(base);
        }
    }
    fn cancel(&mut self, app: &mut App) {
        if let Some(base) = self.base.take() {
            app.restore(base);
        }
    }
    fn busy(&self) -> bool {
        self.base.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if self.base.is_none()
            && let Some(i) = app.edge_at(e.pos)
        {
            app.tint_item(p, i);
        }
    }
}
