//! Tabs of the scenes, above the viewport.

use crate::app::App;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{Key, ScrollArea, TextEdit, Ui};

impl App {
    pub fn page_tabs(&mut self, ui: &mut Ui) {
        ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for i in 0..self.doc.pages.len() {
                    // A menu may have removed one.
                    if i >= self.doc.pages.len() || self.rename_field(ui, i, false) {
                        continue;
                    }
                    let r = ui.selectable_label(self.tabs.current == Some(i), &self.doc.pages[i].name);
                    if r.clicked() {
                        self.go_page(i);
                    }
                    if r.double_clicked() {
                        self.rename_begin(i, false);
                    }
                    r.context_menu(|ui| self.page_menu(ui, i, false));
                }
                if ui.small_button("+").on_hover_text(self.t("Sahne ekle", "Add scene")).clicked() {
                    self.add_page();
                }
            });
        });
    }

    /// `panel` tells the list in the side panel from the tabs: only one of them shows the field.
    pub fn rename_begin(&mut self, i: usize, panel: bool) {
        self.tabs.rename = Some((i, panel, self.doc.pages[i].name.clone()));
    }
    /// The text field in place of a scene being renamed. False when it is not.
    pub fn rename_field(&mut self, ui: &mut Ui, i: usize, panel: bool) -> bool {
        let Some((.., text)) = self.tabs.rename.as_mut().filter(|r| (r.0, r.1) == (i, panel)) else { return false };
        let width = if panel { f32::INFINITY } else { 110.0 };
        let r = TextEdit::singleline(text).desired_width(width).show(ui);
        let (mut state, len, r) = (r.state, text.chars().count(), r.response.response);
        if r.lost_focus() {
            let text = std::mem::take(text);
            self.tabs.rename = None;
            if !ui.input(|i| i.key_pressed(Key::Escape)) {
                self.rename_page(i, &text);
            }
        } else if !r.has_focus() {
            r.request_focus();
            // Typing replaces the old name.
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(len))));
            state.store(ui.ctx(), r.id);
        }
        true
    }

    pub fn page_menu(&mut self, ui: &mut Ui, i: usize, panel: bool) {
        let last = self.doc.pages.len() - 1;
        let mut item = |app: &Self, on: bool, tr, en| {
            let b = ui.add_enabled(on, eframe::egui::Button::new(app.t(tr, en)));
            if b.clicked() {
                ui.close();
            }
            b.clicked()
        };
        if item(self, true, "Güncelle", "Update") {
            self.update_page(i);
        } else if item(self, true, "Yeniden adlandır", "Rename") {
            self.rename_begin(i, panel);
        } else if item(self, i > 0, "Sola taşı", "Move left") {
            self.move_page(i, false);
        } else if item(self, i < last, "Sağa taşı", "Move right") {
            self.move_page(i, true);
        } else if item(self, true, "Ekle", "Add") {
            self.add_page();
        } else if item(self, true, "Sil", "Delete") {
            self.delete_page(i);
        } else if item(self, true, "Oynat / durdur", "Play / stop") {
            self.play(!self.playing());
        }
    }
}
