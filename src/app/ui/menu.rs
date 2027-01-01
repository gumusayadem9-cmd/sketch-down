//! Draws the menus declared in `commands`.

use crate::app::App;
use crate::app::commands::{Entry, MENUS, UNHIDE};
use crate::units::{Format, Unit, Units};
use eframe::egui::{Button, MenuBar, Shape, Stroke, Ui, vec2};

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
                // The fonts have no check mark; one is painted into the space left for it.
                let name = format!("{}{}", if c.on.is_some() { "      " } else { "" }, app.t(c.tr, c.en));
                let r = ui.add_enabled((c.enabled)(app), Button::new(name).shortcut_text(c.shortcut()));
                if c.on.is_some_and(|on| on(app)) {
                    let at = r.rect.left_center();
                    let tick = [(5.0, 0.0), (8.0, 3.5), (13.5, -4.0)].map(|(x, y)| at + vec2(x, y)).to_vec();
                    ui.painter().add(Shape::line(tick, Stroke::new(1.6, ui.visuals().text_color())));
                }
                if r.clicked() {
                    ui.close();
                    let ctx = ui.ctx().clone();
                    (c.run)(app, &ctx);
                }
            }
            Entry::Tool(t) => {
                let key = t.key.map_or("", |k| app.key_name(k));
                if ui.add(Button::new(app.t(t.tr, t.en)).shortcut_text(key)).clicked() {
                    ui.close();
                    app.set_tool(t);
                }
            }
            Entry::Sub(m) => {
                ui.menu_button(app.t(m.tr, m.en), |ui| entries(app, ui, m.entries));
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

pub fn unhide(app: &mut App, ui: &mut Ui) {
    ui.menu_button(app.t("Göster", "Unhide"), |ui| entries(app, ui, UNHIDE));
}

/// What only some things offer.
pub fn particular(app: &mut App, ui: &mut Ui) {
    for c in crate::app::notes::CONTEXT.iter().chain([&&crate::app::tools::axes::ALIGN]) {
        if (c.enabled)(app) {
            entries(app, ui, &[Entry::Cmd(c)]);
        }
    }
}

pub fn settings(app: &mut App, ui: &mut Ui) {
    ui.label(app.t("Birim", "Units"));
    for u in Unit::ALL {
        if ui.radio(app.unit.format == Format::Decimal && app.unit.unit == u, u.name()).clicked() {
            app.set_units(Units { unit: u, format: Format::Decimal, ..app.unit }.settle());
        }
    }
    if ui.button(app.t("Birimler ve adımlar…", "Units and steps…")).clicked() {
        app.units_open = true;
        ui.close();
    }
    ui.separator();
    ui.radio_value(&mut app.turkish, true, "Türkçe");
    ui.radio_value(&mut app.turkish, false, "English");
}
