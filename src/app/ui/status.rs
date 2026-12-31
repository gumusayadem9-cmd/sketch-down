//! Status bar: what to do next, and the measurement being typed.

use crate::app::App;
use eframe::egui::{Align, Color32, Frame, Layout, Stroke, Ui, vec2};

impl App {
    pub fn status(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if self.note.is_empty() {
                let (tr, en) = self.tool().hint();
                ui.label(self.t(tr, en));
            } else {
                ui.label(&self.note);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if self.typed.is_empty() { "—".into() } else { format!("{}▏", self.typed) };
                let frame = Frame::NONE.fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_gray(180)));
                frame.inner_margin(vec2(8.0, 2.0)).show(ui, |ui| {
                    ui.set_min_width(90.0);
                    ui.monospace(text);
                });
                ui.label(self.t("Ölçü", "Measure"));
            });
        });
    }
}
