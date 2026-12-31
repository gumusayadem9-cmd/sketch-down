//! Components in the model; clicking one places another copy.

use crate::app::App;
use crate::app::ui::side::Section;
use eframe::egui::{Button, Ui};

pub static SECTION: Section =
    Section { tr: "Bileşenler", en: "Components", visible: |app| !app.doc.components().is_empty(), show };

fn show(app: &mut App, ui: &mut Ui) {
    let mut pick = None;
    for (def, n) in app.doc.components() {
        let text = format!("{}  ×{n}", app.doc.name(def));
        let b = ui.add_enabled(app.doc.can_place(def), Button::new(text).truncate());
        if b.on_hover_text(app.t("Yeni kopya yerleştir", "Place another copy")).clicked() {
            pick = Some(def);
        }
    }
    if let Some(d) = pick {
        app.place(d);
    }
}
