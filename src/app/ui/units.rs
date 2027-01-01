//! The dialog about units, precision, and the steps the pointer moves in.

use crate::app::App;
use crate::units::{Format, MOST_DIGITS, Unit, Units};
use eframe::egui::{ComboBox, DragValue, Grid, Ui};

/// An example of each, which says more than a name.
const LENGTH: f64 = 2.5146;
const ANGLE: f64 = 0.5404;

impl App {
    pub fn unit_choices(&mut self, ui: &mut Ui) {
        let t = |tr, en| self.t(tr, en);
        let mut u = self.unit;
        ui.heading(t("Birimler ve adımlar", "Units and steps"));
        ui.add_space(4.0);
        Grid::new("units").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Biçim", "Format"));
            let formats = [
                (Format::Decimal, t("Ondalık", "Decimal")),
                (Format::Architectural, t("Mimari (fit ve inç)", "Architectural (feet and inches)")),
                (Format::Engineering, t("Mühendislik (fit)", "Engineering (feet)")),
                (Format::Fractional, t("Kesirli (inç)", "Fractional (inches)")),
            ];
            let name = formats.iter().find(|f| f.0 == u.format).map_or("", |f| f.1);
            ComboBox::from_id_salt("format").width(200.0).selected_text(name).show_ui(ui, |ui| {
                for (f, name) in formats {
                    if ui.selectable_label(u.format == f, name).clicked() {
                        u = Units { format: f, ..u }.settle();
                    }
                }
            });
            ui.end_row();
            if u.format == Format::Decimal {
                ui.label(t("Birim", "Unit"));
                ui.horizontal(|ui| {
                    for unit in Unit::ALL {
                        if ui.selectable_label(u.unit == unit, unit.name()).clicked() {
                            u = Units { unit, ..u }.settle();
                        }
                    }
                });
                ui.end_row();
            }
            ui.label(t("Duyarlık", "Precision"));
            ComboBox::from_id_salt("digits").width(200.0).selected_text(u.fmt(LENGTH)).show_ui(ui, |ui| {
                for digits in 0..=MOST_DIGITS {
                    let text = match u.format {
                        Format::Architectural | Format::Fractional => format!("1/{}\"   {}", 1 << digits, Units { digits, ..u }.fmt(LENGTH)),
                        _ => Units { digits, ..u }.fmt(LENGTH),
                    };
                    ui.selectable_value(&mut u.digits, digits, text);
                }
            });
            ui.end_row();
            ui.checkbox(&mut u.snap_length, t("Uzunluk adımı", "Length step"));
            let mut v = u.length_step / u.metres(1.0);
            let field = DragValue::new(&mut v).speed(0.01).range(0.0001..=1e5).max_decimals(5).suffix(format!(" {}", u.base().name()));
            if ui.add_enabled(u.snap_length, field).changed() {
                u.length_step = u.metres(v);
            }
            ui.end_row();
            ui.label(t("Açı duyarlığı", "Angle precision"));
            ComboBox::from_id_salt("angles").width(200.0).selected_text(u.angle(ANGLE)).show_ui(ui, |ui| {
                for d in 0..=3 {
                    ui.selectable_value(&mut u.angle_digits, d, Units { angle_digits: d, ..u }.angle(ANGLE));
                }
            });
            ui.end_row();
            ui.checkbox(&mut u.snap_angle, t("Açı adımı", "Angle step"));
            ui.add_enabled(u.snap_angle, DragValue::new(&mut u.angle_step).speed(0.1).range(0.1..=90.0).max_decimals(2).suffix("°"));
            ui.end_row();
        });
        ui.weak(t("Yakalanan köşe ve kenarlar adımlardan önce gelir.", "Corners and edges that are snapped to come before steps."));
        ui.add_space(8.0);
        let close = ui.button(t("Kapat", "Close")).clicked();
        self.set_units(u.checked());
        self.units_open &= !close;
    }
}
