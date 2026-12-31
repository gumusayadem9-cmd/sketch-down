//! The side panel: a column of sections.

use super::panels;
use crate::app::App;
use eframe::egui::{ScrollArea, Ui};

pub struct Section {
    pub tr: &'static str,
    pub en: &'static str,
    /// The section is left out while this is false.
    pub visible: fn(&App) -> bool,
    pub show: fn(&mut App, &mut Ui),
}

/// Top to bottom. A new section is a file in `panels` and a line here.
static SECTIONS: &[&Section] = &[&panels::palette::SECTION, &panels::info::SECTION, &panels::components::SECTION];

impl App {
    pub fn side(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut first = true;
            for s in SECTIONS {
                if !(s.visible)(self) {
                    continue;
                }
                if !std::mem::take(&mut first) {
                    ui.separator();
                }
                ui.strong(self.t(s.tr, s.en));
                (s.show)(self, ui);
            }
        });
    }
}
