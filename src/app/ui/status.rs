//! Status bar: what to do next, and the measurement being typed.

use crate::app::App;
use eframe::egui::{Align, Color32, Frame, Layout, RichText, Stroke, Ui, vec2};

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
                let shown = self.reading.borrow().clone();
                let text = if !self.typed.is_empty() {
                    RichText::new(format!("{}▏", self.typed))
                } else if shown.is_empty() {
                    RichText::new("—")
                } else {
                    RichText::new(shown).weak()
                };
                let frame = Frame::NONE.fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_gray(180)));
                frame.inner_margin(vec2(8.0, 2.0)).show(ui, |ui| {
                    ui.set_min_width(90.0);
                    ui.label(text.monospace());
                });
                let (tr, en) = self.tool().measure();
                ui.label(self.t(tr, en));
            });
        });
    }
}
