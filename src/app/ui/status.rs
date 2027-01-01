//! Status bar: what to do next, and the measurement being typed.

use crate::app::App;
use eframe::egui::{Align, Color32, Frame, Layout, RichText, Stroke, Ui, vec2};

impl App {
    pub fn status(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let active = !self.typed.is_empty();
                let line = self.tool_is(&crate::app::tools::line::INFO);
                let shown = self.reading.borrow().clone();
                let text = if !self.typed.is_empty() {
                    RichText::new(format!("{}▏", self.typed))
                } else if shown.is_empty() {
                    RichText::new("—")
                } else {
                    RichText::new(shown)
                };
                let border = if active {Color32::from_rgb(185,89,10)} else {Color32::from_rgb(45,99,158)};
                let fill = if active {Color32::from_rgb(255,241,208)} else {Color32::from_rgb(235,245,255)};
                Frame::NONE.fill(fill).stroke(Stroke::new(1.5,border)).corner_radius(4.)
                    .inner_margin(vec2(10.0, 5.0)).show(ui, |ui| {
                    ui.set_min_width(140.0);
                    ui.label(text.monospace().size(16.).strong().color(Color32::from_rgb(20,38,58)));
                });
                let (tr, en) = self.tool().measure();
                ui.strong(self.t(tr, en));
                if line && self.retypable && ui.button(self.t("Son çizgiyi düzenle","Edit last line")).clicked() {
                    self.clear_input();
                    self.with_tool(|t,_| t.edit_last_line());
                }
                let (tr,en) = self.tool().hint();
                let hint = if self.note.is_empty() {self.t(tr,en)} else {&self.note};
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(eframe::egui::Label::new(hint).truncate()).on_hover_text(hint);
                });
        });
    }
}
