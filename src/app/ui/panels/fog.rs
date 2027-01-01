//! Fog.

use crate::app::App;
use crate::app::ui::side::{Section, percent};
use eframe::egui::Ui;

pub static SECTION: Section = Section { tr: "Sis", en: "Fog", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    let t = |tr, en| if app.turkish { tr } else { en };
    let (f, paper) = (&mut app.look.fog, app.look.style.background);
    ui.checkbox(&mut f.on, t("Sisi göster", "Show fog"));
    ui.add_enabled_ui(f.on, |ui| {
        ui.add(percent(&mut f.start, -50.0..=300.0, t("başlangıç", "start")));
        ui.add(percent(&mut f.end, -50.0..=300.0, t("bitiş", "end")));
        f.end = f.end.max(f.start);
        ui.small(t("0 %: modelin yakın yüzü, 100 %: uzak yüzü", "0%: the model's near side, 100%: its far side"));
        let mut plain = f.color.is_none();
        if ui.checkbox(&mut plain, t("Arka plan rengini kullan", "Use background colour")).changed() {
            f.color = (!plain).then_some(paper);
        }
        if let Some(c) = &mut f.color {
            ui.color_edit_button_srgb(c);
        }
    });
}
