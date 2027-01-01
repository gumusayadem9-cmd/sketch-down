//! Tags: switching things on and off together.

use crate::app::App;
use crate::app::organise::Naming;
use crate::app::ui::rows::{COLOURS, EYE, FOLDER, NO_PEN, PEN, PLUS, SHUT, button, mark, name_field};
use crate::app::ui::side::Section;
use eframe::egui::{Button, Ui};

pub static SECTION: Section = Section { tr: "Etiketler", en: "Tags", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if button(ui, true, PLUS, app.t("Etiket ekle", "Add a tag")) {
            app.add_tag();
        }
        if button(ui, true, FOLDER, app.t("Klasör ekle", "Add a folder")) {
            app.add_tag_folder();
        }
        let any = !app.doc.tags.list.is_empty();
        let tip = if app.color_by_tag {
            app.t("Kendi renklerini göster", "Show things in their own colours")
        } else {
            app.t("Etiket renkleriyle göster", "Show things in the colours of their tags")
        };
        if button(ui, any || app.color_by_tag, COLOURS, tip) {
            app.show_by_tag(!app.color_by_tag);
        }
    });
    if app.doc.tags.is_empty() {
        ui.weak(app.t("Etiketler, bir arada gizlenip gösterilecek şeyleri işaretler", "Tags mark what is to be shown and hidden together"));
        return;
    }
    if !app.doc.tags.list.is_empty() {
        ui.horizontal(|ui| {
            // Under the others: an eye and a colour take this much.
            ui.add_space(18.0 + 20.0 + 2.0 * ui.spacing().item_spacing.x);
            pen(ui, app, 0);
            ui.label(app.t("Etiketsiz", "Untagged"));
        });
    }
    let tags = app.doc.tags.clone();
    for f in &tags.folders {
        ui.horizontal(|ui| {
            eye(ui, app, f.visible, |app| app.edit_tags(|t| t.folder_mut(f.id, |f| f.visible = !f.visible)));
            mark(ui, f.visible, FOLDER, app.t("Klasör", "Folder"));
            name(ui, app, Naming::Folder(f.id), &f.name);
        });
        ui.indent(("folder", f.id), |ui| tags.list.iter().filter(|t| t.folder == f.id).for_each(|t| tag(ui, app, t.id)));
    }
    tags.list.iter().filter(|t| t.folder == 0).for_each(|t| tag(ui, app, t.id));
}

fn eye(ui: &mut Ui, app: &mut App, on: bool, flip: impl FnOnce(&mut App)) {
    let tip = if on { app.t("Gizle", "Hide") } else { app.t("Göster", "Show") };
    if mark(ui, on, if on { EYE } else { SHUT }, tip).clicked() {
        flip(app);
    }
}

fn tag(ui: &mut Ui, app: &mut App, id: u32) {
    // A menu may have removed it.
    let Some(t) = app.doc.tags.get(id).cloned() else { return };
    ui.horizontal(|ui| {
        eye(ui, app, t.visible, |app| app.edit_tags(|t| t.tag_mut(id, |t| t.visible = !t.visible)));
        let mut c = t.color;
        let swatch = ui.scope(|ui| {
            ui.spacing_mut().interact_size.x = 20.0;
            ui.color_edit_button_srgb(&mut c)
        });
        if swatch.inner.clicked() {
            app.ongoing = None;
        }
        if swatch.inner.changed() {
            app.colour_tag(id, c);
        }
        pen(ui, app, id);
        name(ui, app, Naming::Tag(id), &t.name);
    });
}

/// Shows and chooses which tag new things get.
fn pen(ui: &mut Ui, app: &mut App, id: u32) {
    let on = app.current_tag() == id;
    let tip = if on { app.t("Yeni çizilenler bu etiketi alır", "New things get this tag") } else { app.t("Yeni çizilenlere bunu ver", "Give this to new things") };
    if mark(ui, on, if on { PEN } else { NO_PEN }, tip).clicked() && !on {
        app.draw_on(id);
    }
}

fn name(ui: &mut Ui, app: &mut App, what: Naming, text: &str) {
    if let Some((_, text)) = app.order.naming.as_mut().filter(|n| n.0 == what) {
        if let Some(done) = name_field(ui, text) {
            app.order.naming = None;
            done.into_iter().for_each(|name| app.rename(&what, name));
        }
        return;
    }
    let on = matches!(what, Naming::Tag(id) if app.tag_selected() == Some(Some(id)));
    let r = ui.add(Button::selectable(on, text).truncate());
    let tip = app.t("Çift tıkla: yeniden adlandır · Sağ tıkla: seçime ata ve diğerleri", "Double-click: rename · Right-click: assign to the selection and more");
    let r = r.on_hover_text(tip);
    if r.double_clicked() {
        app.order.naming = Some((what.clone(), text.to_owned()));
    }
    r.context_menu(|ui| menu(ui, app, what, text));
}

fn menu(ui: &mut Ui, app: &mut App, what: Naming, text: &str) {
    let mut item = |app: &App, on: bool, tr, en| {
        let clicked = ui.add_enabled(on, Button::new(app.t(tr, en))).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };
    if let Naming::Tag(id) = what {
        if item(app, app.current_tag() != id, "Yeni çizilenlere ver", "Use for new things") {
            app.draw_on(id);
        }
        if item(app, !app.sel.is_empty(), "Seçime ata", "Assign to the selection") {
            app.tag_selection(id);
        }
        if item(app, true, "Etiketlileri seç", "Select what has it") {
            app.select_tagged(id);
        }
    }
    if item(app, true, "Yeniden adlandır", "Rename") {
        app.order.naming = Some((what.clone(), text.to_owned()));
    }
    if item(app, true, "Sil", "Delete") {
        match what {
            Naming::Tag(id) => app.remove_tag(id),
            Naming::Folder(id) => app.edit_tags(|t| t.remove_folder(id)),
            Naming::Inst(_) => {}
        }
        return;
    }
    let tags = app.doc.tags.clone();
    let Some(t) = (if let Naming::Tag(id) = what { tags.get(id) } else { None }) else { return };
    if !tags.folders.is_empty() {
        ui.menu_button(app.t("Klasöre taşı", "Move to folder"), |ui| {
            let none = (0, app.t("Klasörsüz", "No folder"));
            for (id, name) in std::iter::once(none).chain(tags.folders.iter().map(|f| (f.id, &f.name[..]))) {
                if ui.radio(t.folder == id, name).clicked() {
                    app.edit_tags(|x| x.tag_mut(t.id, |t| t.folder = id));
                    ui.close();
                }
            }
        });
    }
}

/// The tag of the selection, as a list to choose from.
pub fn choose(app: &mut App, ui: &mut Ui) {
    let Some(now) = app.tag_selected() else { return };
    let none = app.t("Etiketsiz", "Untagged");
    let text = match now {
        None => app.t("(karışık)", "(mixed)").to_owned(),
        Some(id) => app.doc.tags.get(id).map_or(none.to_owned(), |t| t.name.clone()),
    };
    let tags = app.doc.tags.clone();
    eframe::egui::ComboBox::from_id_salt("tag").selected_text(text).width(ui.available_width() - 70.0).show_ui(ui, |ui| {
        for (id, name) in std::iter::once((0, none)).chain(tags.list.iter().map(|t| (t.id, &t.name[..]))) {
            if ui.selectable_label(now == Some(id), name).clicked() {
                app.tag_selection(id);
            }
        }
        ui.separator();
        if ui.button(app.t("Yeni etiket", "New tag")).clicked() {
            app.tag_anew();
            ui.close();
        }
    });
}
