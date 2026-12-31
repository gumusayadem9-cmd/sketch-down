//! Colour for the paint tool.

use crate::app::App;
use crate::app::tools::paint;
use crate::app::ui::side::Section;
use eframe::egui::{Color32, Grid, Sense, Stroke, StrokeKind, Ui, vec2};

pub static SECTION: Section = Section { tr: "Renkler", en: "Colours", visible: |_| true, show };

const PALETTE: [[u8; 3]; 16] = [
    [245, 245, 240], [201, 203, 207], [122, 126, 133], [52, 55, 61],
    [196, 87, 65], [224, 137, 62], [240, 196, 83], [150, 176, 84],
    [71, 133, 90], [84, 163, 168], [83, 137, 196], [60, 80, 140],
    [139, 94, 60], [193, 154, 107], [222, 196, 160], [168, 110, 150],
];
pub const DEFAULT: [u8; 3] = PALETTE[4];

fn choose(app: &mut App, c: Option<[u8; 3]>) {
    app.color = c;
    app.set_tool(&paint::INFO);
}

fn show(app: &mut App, ui: &mut Ui) {
    Grid::new("palette").spacing([5.0, 5.0]).show(ui, |ui| {
        for (i, c) in PALETTE.into_iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(vec2(32.0, 24.0), Sense::click());
            ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(c[0], c[1], c[2]));
            let on = app.color == Some(c);
            let s = if on { Stroke::new(2.0, Color32::from_rgb(40, 110, 230)) } else { Stroke::new(1.0, Color32::from_gray(190)) };
            ui.painter().rect_stroke(rect, 4.0, s, StrokeKind::Inside);
            if r.clicked() {
                choose(app, Some(c));
            }
            if i % 4 == 3 {
                ui.end_row();
            }
        }
    });
    ui.horizontal(|ui| {
        let mut c = app.color.unwrap_or([245, 245, 240]);
        if ui.color_edit_button_srgb(&mut c).changed() {
            choose(app, Some(c));
        }
        if ui.selectable_label(app.color.is_none(), app.t("Boyayı kaldır", "Remove paint")).clicked() {
            choose(app, None);
        }
    });
}
