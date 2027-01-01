//! The side panel: a column of sections that fold and can be switched off in the Window menu.

use super::panels;
use crate::app::App;
use eframe::egui::{CollapsingHeader, RichText, ScrollArea, Slider, Ui};

pub struct Section {
    pub tr: &'static str,
    /// Also identifies the section in the settings.
    pub en: &'static str,
    /// The section is left out while this is false.
    pub visible: fn(&App) -> bool,
    pub show: fn(&mut App, &mut Ui),
}

/// Top to bottom. A new section is a file in `panels` and a line here.
static SECTIONS: &[&Section] = &[
    &panels::materials::SECTION,
    &panels::info::SECTION,
    &panels::components::SECTION,
    &panels::tags::SECTION,
    &panels::outliner::SECTION,
    &panels::styles::SECTION,
    &panels::scenes::SECTION,
    &panels::shadows::SECTION,
    &panels::fog::SECTION,
];

/// Folded until opened; everything else starts open. egui remembers changes while the program runs.
static FOLDED: &[&Section] =
    &[&panels::tags::SECTION, &panels::outliner::SECTION, &panels::styles::SECTION, &panels::scenes::SECTION, &panels::shadows::SECTION, &panels::fog::SECTION];

impl App {
    pub fn side(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // Leaves room for a slider's value and name, so that the content never widens the panel.
            // The upper limit keeps one that does from growing together with the panel.
            ui.spacing_mut().slider_width = (ui.available_width() - 140.0).clamp(50.0, 200.0);
            for s in SECTIONS {
                if !(s.visible)(self) || self.settings.hidden_panels.iter().any(|h| h == s.en) {
                    continue;
                }
                let folded = FOLDED.iter().any(|f| std::ptr::eq(*f, *s));
                CollapsingHeader::new(RichText::new(self.t(s.tr, s.en)).strong())
                    .id_salt(s.en)
                    .default_open(!folded)
                    .show_unindented(ui, |ui| {
                        (s.show)(self, ui);
                        ui.add_space(4.0);
                    });
                ui.separator();
            }
        });
    }
}

/// A check box for each section.
pub fn panel_switches(app: &mut App, ui: &mut Ui) {
    for s in SECTIONS {
        let hidden = &mut app.settings.hidden_panels;
        let mut on = !hidden.iter().any(|h| h == s.en);
        if ui.checkbox(&mut on, if app.turkish { s.tr } else { s.en }).changed() {
            if on {
                hidden.retain(|h| h != s.en);
            } else {
                hidden.push(s.en.to_owned());
            }
        }
    }
}

/// Slider for a fraction, shown as a percentage.
pub fn percent<'a>(v: &'a mut f32, range: std::ops::RangeInclusive<f64>, name: &str) -> Slider<'a> {
    let set = move |x: Option<f64>| {
        if let Some(x) = x {
            *v = x as f32 / 100.0;
        }
        *v as f64 * 100.0
    };
    Slider::from_get_set(range, set).fixed_decimals(0).suffix(" %").text(name)
}
