//! Painting faces with the colour chosen in the side panel.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::render::Item;
use eframe::egui::{Color32, Key, Painter};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Boya",
    en: "Paint",
    key: Some(Key::B),
    icon: |i| {
        i.fill(&[(5., 10.), (13., 4.), (19., 12.), (11., 18.)]);
        i.dot(19.5, 17.5, 2.6);
    },
    make: || Box::new(Paint),
};

struct Paint;

impl Tool for Paint {
    fn hint(&self) -> (&'static str, &'static str) {
        ("Boyanacak yüzeyi tıkla", "Click a face to paint")
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let Some(f) = app.face_at(e.pos) else { return app.hint_locked(e.pos) };
        // A selected face stands for the whole selection.
        let targets = if app.sel.contains(&Item::Face(f)) { app.selected_faces() } else { vec![f] };
        let c = app.color;
        app.edit(|m| targets.iter().for_each(|&f| m.paint(f, c)));
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(f) = app.face_at(e.pos) {
            let [r, g, b] = app.color.unwrap_or([245, 245, 240]);
            app.tint_face(p, f, Color32::from_rgba_unmultiplied(r, g, b, 170));
        }
    }
}
