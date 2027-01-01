//! The tree of groups and components.

use crate::app::App;
use crate::app::organise::Naming;
use crate::app::ui::rows::{COMPONENT, DOWN, EYE, GROUP, LOCKED, OPEN, RIGHT, SHUT, mark, name_field};
use crate::app::ui::side::Section;
use crate::render::Item;
use eframe::egui::{Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};

pub static SECTION: Section = Section { tr: "Ağaç", en: "Outliner", visible: |_| true, show };

struct Row {
    path: Vec<usize>,
    def: usize,
    open: bool,
    parent: bool,
}

/// Rows of the tree that are unfolded; always so the way to what is being edited, and that.
fn rows(app: &App, def: usize, at: &mut Vec<usize>, out: &mut Vec<Row>) {
    for (i, x) in app.doc.inside(def).iter().enumerate() {
        at.push(i);
        let parent = !app.doc.inside(x.def).is_empty();
        let open = parent && (app.order.open.contains(at) || app.doc.path().starts_with(at));
        out.push(Row { path: at.clone(), def: x.def, open, parent });
        if open {
            rows(app, x.def, at, out);
        }
        at.pop();
    }
}

fn show(app: &mut App, ui: &mut Ui) {
    let mut list = vec![];
    rows(app, 0, &mut vec![], &mut list);
    if list.is_empty() {
        ui.weak(app.t("Henüz grup ya da bileşen yok", "No groups or components yet"));
        return;
    }
    let high = 20.0;
    ui.spacing_mut().item_spacing.y = 1.0;
    top(app, ui, high);
    let area = ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).id_salt("tree");
    area.show_rows(ui, high, list.len(), |ui, range| range.for_each(|k| row(app, ui, &list[k], high)));
}

/// What is not in any group; dropping something here takes it out.
fn top(app: &mut App, ui: &mut Ui, high: f32) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
    let bold = app.doc.path().is_empty();
    let c = ui.visuals().text_color();
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(3), ui.visuals().widgets.hovered.weak_bg_fill);
    }
    ui.painter().text(
        rect.left_center() + vec2(4.0, 0.0),
        Align2::LEFT_CENTER,
        app.t("Model", "Model"),
        FontId::proportional(13.0),
        if bold { c } else { c.gamma_multiply(0.7) },
    );
    drop_here(app, ui, &r, &[]);
    if r.clicked() {
        app.open_path(&[]);
    }
}

fn drop_here(app: &mut App, ui: &Ui, r: &eframe::egui::Response, to: &[usize]) {
    if r.dnd_hover_payload::<Vec<usize>>().is_some_and(|p| !to.starts_with(&p)) {
        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.5, Color32::from_rgb(40, 110, 230)), StrokeKind::Inside);
    }
    if let Some(from) = r.dnd_release_payload::<Vec<usize>>() {
        app.move_into(&from, to);
    }
}

fn row(app: &mut App, ui: &mut Ui, row: &Row, high: f32) {
    // A click on an earlier one may have changed the tree.
    let Some(x) = app.doc.inst_at(&row.path).copied() else { return };
    let (depth, name) = (row.path.len(), app.doc.name(row.def).to_owned());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
    let ui = &mut ui.new_child(eframe::egui::UiBuilder::new().id_salt(&row.path).max_rect(rect).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)));
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.add_space(12.0 * depth as f32 - 8.0);
    if row.parent {
        let tip = if row.open { app.t("Katla", "Fold") } else { app.t("Aç", "Unfold") };
        if mark(ui, true, if row.open { DOWN } else { RIGHT }, tip).clicked() && !app.order.open.remove(&row.path) {
            app.order.open.insert(row.path.clone());
        }
    } else {
        ui.add_space(20.0);
    }
    let naming = Naming::Inst(row.path.clone());
    if let Some((_, text)) = app.order.naming.as_mut().filter(|n| n.0 == naming) {
        if let Some(done) = name_field(ui, text) {
            app.order.naming = None;
            done.into_iter().for_each(|name| app.rename(&naming, name));
        }
        return;
    }
    let way = &row.path[..depth - 1];
    let here = way == app.doc.path();
    let selected = here && app.sel.contains(&Item::Inst(row.path[depth - 1] as u32));
    let editing = app.doc.path().starts_with(&row.path);
    let shown = x.hidden == 0 && app.doc.tags.shows(x.tag);
    let wide = (rect.right() - ui.cursor().left() - 42.0).max(20.0);
    let (area, r) = ui.allocate_exact_size(vec2(wide, high), Sense::click_and_drag());
    if selected || r.hovered() {
        let fill = if selected { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.hovered.weak_bg_fill };
        ui.painter().rect_filled(area, CornerRadius::same(3), fill);
    }
    let c = ui.visuals().text_color().gamma_multiply(if shown { 1.0 } else { 0.45 });
    let icon = if app.doc.is_component(row.def) { COMPONENT } else { GROUP };
    let p = ui.painter().with_clip_rect(area);
    let square = Rect::from_center_size(area.left_center() + vec2(10.0, 0.0), vec2(14.0, 14.0));
    icon(&crate::icons::Icon::new(&p, square, c));
    // The one being edited stands out, as its content does in the view.
    let c = if editing { Color32::from_rgb(25, 90, 220) } else { c };
    p.text(area.left_center() + vec2(21.0, 0.0), Align2::LEFT_CENTER, &name, FontId::proportional(13.0), c);
    let marks = [(shown, if x.hidden == 0 { EYE } else { SHUT }), (x.locked, if x.locked { LOCKED } else { OPEN })];
    let tips = [
        if x.hidden == 0 { app.t("Gizle", "Hide") } else { app.t("Göster", "Show") },
        if x.locked { app.t("Kilidi aç", "Unlock") } else { app.t("Kilitle", "Lock") },
    ];
    for (k, (on, icon)) in marks.into_iter().enumerate() {
        if mark(ui, on, icon, tips[k]).clicked() {
            if k == 0 { app.hide_at(&row.path, x.hidden == 0) } else { app.lock_at(&row.path, !x.locked) }
            return;
        }
    }
    r.dnd_set_drag_payload(row.path.clone());
    if r.dragged() {
        ui.set_cursor_icon(CursorIcon::Grabbing);
    }
    drop_here(app, ui, &r, &row.path);
    if r.double_clicked() {
        app.open_path(&row.path);
    } else if r.clicked() {
        app.select_at(&row.path, ui.input(|i| i.modifiers));
    }
    r.context_menu(|ui| {
        let mut item = |app: &App, tr, en| {
            let clicked = ui.add(Button::new(app.t(tr, en))).clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if item(app, "İçini düzenle", "Edit inside") {
            app.open_path(&row.path);
        }
        if item(app, "Yeniden adlandır", "Rename") {
            app.order.naming = Some((naming.clone(), name.clone()));
        }
        if item(app, "Yakınlaş", "Zoom to it") {
            app.select_at(&row.path, Default::default());
            app.zoom_selection();
        }
        if depth > 1 && item(app, "Bir üste çıkar", "Move up a level") {
            app.move_into(&row.path, &row.path[..depth - 2]);
        }
    });
}
