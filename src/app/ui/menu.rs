//! Draws the menus declared in `commands`.

use crate::app::App;
use crate::app::commands::{Entry, MENUS, UNHIDE};
use crate::units::Unit;
use eframe::egui::{Button, MenuBar, Ui};

impl App {
    pub fn menu(&mut self, ui: &mut Ui) {
        MenuBar::new().ui(ui, |ui| {
            for m in MENUS {
                ui.menu_button(self.t(m.tr, m.en), |ui| entries(self, ui, m.entries));
            }
            if ui.button(self.t("Yardım", "Help")).clicked() {
                self.help = true;
            }
        });
    }
}

pub fn entries(app: &mut App, ui: &mut Ui, list: &[Entry]) {
    for e in list {
        match e {
            Entry::Cmd(c) => {
                let b = Button::new(app.t(c.tr, c.en)).shortcut_text(c.shortcut());
                if ui.add_enabled((c.enabled)(app), b).clicked() {
                    ui.close();
                    let ctx = ui.ctx().clone();
                    (c.run)(app, &ctx);
                }
            }
            Entry::Line => {
                ui.separator();
            }
            Entry::Custom(f) => f(app, ui),
        }
    }
}

pub fn edit_inside(app: &mut App, ui: &mut Ui) {
    if let Some(i) = app.sole_inst()
        && ui.button(app.t("İçini düzenle", "Edit inside")).clicked()
    {
        app.open_group(i);
        ui.close();
    }
}

pub fn grid_switch(app: &mut App, ui: &mut Ui) {
    let name = app.t("Izgara ve eksenler", "Grid and axes");
    ui.checkbox(&mut app.grid, name);
}

pub fn hidden_switch(app: &mut App, ui: &mut Ui) {
    let mut on = app.show_hidden;
    if ui.checkbox(&mut on, app.t("Gizli geometri", "Hidden geometry")).changed() {
        app.cancel();
        app.set_show_hidden(on);
    }
}

pub fn unhide(app: &mut App, ui: &mut Ui) {
    ui.menu_button(app.t("Göster", "Unhide"), |ui| entries(app, ui, UNHIDE));
}

pub fn settings(app: &mut App, ui: &mut Ui) {
    ui.label(app.t("Birim", "Units"));
    for u in Unit::ALL {
        ui.radio_value(&mut app.unit, u, u.name());
    }
    ui.separator();
    ui.radio_value(&mut app.turkish, true, "Türkçe");
    ui.radio_value(&mut app.turkish, false, "English");
}
