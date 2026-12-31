//! Saved views.

use crate::app::App;
use crate::app::ui::side::Section;
use eframe::egui::Ui;

pub static SECTION: Section = Section { tr: "Sahneler", en: "Scenes", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    let n = app.doc.pages.len();
    let current = app.tabs.current.filter(|i| *i < n);
    ui.horizontal_wrapped(|ui| {
        if ui.button("+").on_hover_text(app.t("Şu anki görünümü sahne olarak ekle", "Add the present view as a scene")).clicked() {
            app.add_page();
        }
        let on = |ui: &mut Ui, ok: bool, icon: &str, tip| {
            let b = ui.add_enabled(ok, eframe::egui::Button::new(icon));
            b.on_hover_text(tip).clicked()
        };
        let i = current.unwrap_or(0);
        let some = current.is_some();
        if on(ui, some, "⟳", app.t("Seçili sahneyi şu anki görünümle güncelle", "Update the scene with the present view")) {
            app.update_page(i);
        }
        if on(ui, some, "-", app.t("Sahneyi sil", "Delete the scene")) {
            app.delete_page(i);
        }
        if on(ui, some && i > 0, "⬆", app.t("Öne al", "Move up")) {
            app.move_page(i, false);
        }
        if on(ui, some && i + 1 < n, "⬇", app.t("Geriye al", "Move down")) {
            app.move_page(i, true);
        }
        let playing = app.playing();
        let tip = app.t("Sahneleri oynat (durdurmak için Esc)", "Play the scenes (Esc stops)");
        if on(ui, n > 0, if playing { "⏸" } else { "▶" }, tip) {
            app.play(!playing);
        }
    });
    if n == 0 {
        ui.weak(app.t("Bir görünümü saklamak için + düğmesine bas", "Press + to keep a view"));
    }
    for i in 0..n {
        if i >= app.doc.pages.len() || app.rename_field(ui, i, f32::INFINITY) {
            continue;
        }
        let name = app.doc.pages[i].name.clone();
        let r = ui.selectable_label(app.tabs.current == Some(i), name);
        if r.double_clicked() {
            app.tabs.rename = Some((i, app.doc.pages[i].name.clone()));
        } else if r.clicked() {
            app.go_page(i);
        }
        r.context_menu(|ui| app.page_menu(ui, i));
    }
}
