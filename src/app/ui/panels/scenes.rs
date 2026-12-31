//! Saved views.

use crate::app::App;
use crate::app::ui::side::Section;
use crate::icons::Icon;
use eframe::egui::{Button, Rect, Role, Ui, WidgetInfo, vec2};

pub static SECTION: Section = Section { tr: "Sahneler", en: "Scenes", visible: |_| true, show };

const PLUS: fn(&Icon) = |i| {
    i.line(&[(5., 12.), (19., 12.)]);
    i.line(&[(12., 5.), (12., 19.)]);
};
const MINUS: fn(&Icon) = |i| i.line(&[(5., 12.), (19., 12.)]);
const UPDATE: fn(&Icon) = |i| {
    let arc = |k: i32| {
        let a = -0.4 - k as f32 * 0.33;
        (12. + 7. * a.cos(), 12. + 7. * a.sin())
    };
    i.line(&(0..16).map(arc).collect::<Vec<_>>());
    i.line(&[(14.5, 7.5), (18.8, 9.2), (20.2, 4.8)]);
};
const UP: fn(&Icon) = |i| i.line(&[(6., 15.), (12., 8.), (18., 15.)]);
const DOWN: fn(&Icon) = |i| i.line(&[(6., 9.), (12., 16.), (18., 9.)]);
const PLAY: fn(&Icon) = |i| i.fill(&[(7., 5.), (19., 12.), (7., 19.)]);
const PAUSE: fn(&Icon) = |i| {
    i.line(&[(8., 5.), (8., 19.)]);
    i.line(&[(16., 5.), (16., 19.)]);
};

fn button(ui: &mut Ui, on: bool, icon: fn(&Icon), tip: &str) -> bool {
    let r = ui.add_enabled(on, Button::new("").min_size(vec2(26.0, 24.0)));
    let color = ui.visuals().text_color().gamma_multiply(if on { 1.0 } else { 0.4 });
    icon(&Icon::new(ui.painter(), Rect::from_center_size(r.rect.center(), vec2(18.0, 18.0)), color));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, on, tip));
    r.on_hover_text(tip).clicked()
}

fn show(app: &mut App, ui: &mut Ui) {
    let n = app.doc.pages.len();
    let current = app.tabs.current.filter(|i| *i < n);
    let (i, some, playing) = (current.unwrap_or(0), current.is_some(), app.playing());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if button(ui, true, PLUS, app.t("Şu anki görünümü sahne olarak ekle", "Add the present view as a scene")) {
            app.add_page();
        }
        if button(ui, some, MINUS, app.t("Sahneyi sil", "Delete the scene")) {
            app.delete_page(i);
        }
        if button(ui, some, UPDATE, app.t("Seçili sahneyi şu anki görünümle güncelle", "Update the scene with the present view")) {
            app.update_page(i);
        }
        if button(ui, some && i > 0, UP, app.t("Öne al", "Move up")) {
            app.move_page(i, false);
        }
        if button(ui, some && i + 1 < n, DOWN, app.t("Geriye al", "Move down")) {
            app.move_page(i, true);
        }
        let tip = app.t("Sahneleri oynat (durdurmak için Esc)", "Play the scenes (Esc stops)");
        if button(ui, n > 0, if playing { PAUSE } else { PLAY }, tip) {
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
