//! Materials: what the paint tool paints with, and editing it.

use crate::app::App;
use crate::app::ui::side::Section;
use crate::material::{Material, Paint, stock};
use crate::units::Units;
use eframe::egui::{Align2, Button, Color32, DragValue, FontId, Popup, Rect, Response, Sense, Slider, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::sync::Arc;

pub static SECTION: Section = Section { tr: "Malzemeler", en: "Materials", visible: |_| true, show };

const PALETTE: [[u8; 3]; 16] = [
    [245, 245, 240], [201, 203, 207], [122, 126, 133], [52, 55, 61],
    [196, 87, 65], [224, 137, 62], [240, 196, 83], [150, 176, 84],
    [71, 133, 90], [84, 163, 168], [83, 137, 196], [60, 80, 140],
    [139, 94, 60], [193, 154, 107], [222, 196, 160], [168, 110, 150],
];
pub const DEFAULT: [u8; 3] = PALETTE[4];

/// What a swatch shows.
struct Look {
    rgb: [u8; 3],
    alpha: u8,
    image: Option<TextureHandle>,
}

fn look(app: &mut App, ui: &Ui, p: Paint) -> Look {
    match p.id().and_then(|id| app.doc.material(id)).cloned() {
        Some(m) => Look { rgb: m.color, alpha: m.alpha, image: app.thumb(ui.ctx(), &m) },
        None => Look { rgb: app.rgb(p).unwrap_or([255; 3]), alpha: 255, image: None },
    }
}

fn draw(ui: &Ui, rect: Rect, l: &Look, on: bool) {
    let p = ui.painter_at(rect);
    if l.alpha < 255 || l.image.is_some() {
        // Dark corners show through what is clear.
        p.rect_filled(rect, 3.0, Color32::WHITE);
        let half = rect.size() / 2.0;
        for at in [rect.min, rect.center()] {
            p.rect_filled(Rect::from_min_size(at, half), 0.0, Color32::from_gray(120));
        }
    }
    match &l.image {
        Some(t) => p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(l.alpha)),
        None => p.rect_filled(rect, 3.0, Color32::from_rgba_unmultiplied(l.rgb[0], l.rgb[1], l.rgb[2], l.alpha)),
    };
    let s = if on { Stroke::new(2.5, Color32::from_rgb(40, 110, 230)) } else { Stroke::new(1.0, Color32::from_gray(170)) };
    p.rect_stroke(rect, 3.0, s, StrokeKind::Inside);
}

fn swatch(app: &mut App, ui: &mut Ui, p: Paint, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 26.0), Sense::click());
    let l = look(app, ui, p);
    draw(ui, rect, &l, app.color == Some(p));
    if r.clicked() {
        app.choose_paint(Some(p));
    }
    r.on_hover_text(name)
}

fn show(app: &mut App, ui: &mut Ui) {
    app.settle_material(ui.ctx());
    chosen(app, ui);
    ui.add_space(4.0);
    ui.strong(app.t("Hazır", "Ready-made"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for m in stock::all() {
            let name = app.material_name(m);
            swatch(app, ui, Paint::of(m.id), &name);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for c in PALETTE {
            swatch(app, ui, c.into(), &hex(c));
        }
    });
    // Last, so that the swatches above stay where they are when the first use adds one.
    let used = app.paints_in_use();
    let count = |p: Paint| used.iter().find(|u| u.0 == p).map_or(0, |u| u.1);
    let own: Vec<(Paint, String)> = app.doc.materials.iter().map(|m| (Paint::of(m.id), app.material_name(m))).collect();
    let plain = used.iter().filter(|(p, _)| p.id().is_none());
    let own: Vec<_> = own.into_iter().chain(plain.map(|(p, _)| (*p, hex(app.rgb(*p).unwrap_or_default())))).collect();
    if !own.is_empty() {
        ui.add_space(4.0);
        ui.strong(app.t("Modeldekiler", "In the model"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (p, name) in &own {
                let n = count(*p);
                let r = swatch(app, ui, *p, &format!("{name}  ×{n}"));
                Popup::context_menu(&r).show(|ui| {
                    if ui.button(app.t("Düzenle", "Edit")).clicked() {
                        app.choose_paint(Some(*p));
                        app.materials.open = true;
                    }
                    if ui.add_enabled(n > 0, Button::new(app.t("Bununla boyalıları seç", "Select all with this"))).clicked() {
                        app.select_paint(*p);
                    }
                    if ui.button(app.t("Sil", "Delete")).clicked() {
                        app.delete_paint(*p);
                    }
                });
            }
        });
        let idle = own.iter().any(|(p, _)| count(*p) == 0);
        if idle && ui.small_button(app.t("Kullanılmayanları at", "Drop unused")).clicked() {
            app.drop_unused_materials();
        }
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// What the selected faces have in front and behind; a click paints that side.
pub fn sides(app: &mut App, ui: &mut Ui) {
    let (m, faces) = (&app.doc.model, app.selected_faces());
    let on = |back: bool| {
        let mut all = faces.iter().filter_map(|f| m.face(*f)).map(|f| f.color.on(back).map(Paint::bare));
        let first = all.next().flatten();
        (first, all.all(|c| c == first))
    };
    let found = [on(false), on(true)];
    ui.horizontal(|ui| {
        for ((paint, same), back) in found.into_iter().zip([false, true]) {
            let (rect, r) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let style = app.look.style;
            let l = paint.map_or(Look { rgb: if back { style.back } else { style.front }, alpha: 255, image: None }, |p| look(app, ui, p));
            if same {
                draw(ui, rect, &l, false);
            } else {
                ui.painter_at(rect).text(rect.center(), Align2::CENTER_CENTER, "?", FontId::proportional(14.0), ui.visuals().weak_text_color());
            }
            if r.on_hover_text(app.t("Bu yanı seçili malzemeyle boya", "Paint this side with the chosen material")).clicked() {
                app.paint_selected(back);
            }
            ui.label(if back { app.t("Arka", "Back") } else { app.t("Ön", "Front") });
        }
    });
}

/// What is being painted with, and its details.
fn chosen(app: &mut App, ui: &mut Ui) {
    let Some(p) = app.color else {
        ui.horizontal(|ui| {
            ui.label(app.t("Boyayı kaldırıyor", "Removing paint"));
            if ui.button(app.t("Yeni", "New")).clicked() {
                app.new_material();
            }
        });
        return;
    };
    let m: Arc<Material> = match p.id().and_then(|id| app.doc.material(id)) {
        Some(m) => m.clone(),
        None => Arc::new(Material { id: 0, name: hex(app.rgb(p).unwrap_or_default()), color: app.rgb(p).unwrap_or([255; 3]), alpha: 255, texture: None }),
    };
    ui.horizontal(|ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
        let l = look(app, ui, p);
        draw(ui, rect, &l, false);
        if r.on_hover_text(app.t("Bununla boya", "Paint with this")).clicked() {
            app.choose_paint(Some(p));
        }
        ui.vertical(|ui| {
            ui.label(app.material_name(&m));
            ui.horizontal(|ui| {
                if ui.button(app.t("Yeni", "New")).clicked() {
                    app.new_material();
                }
                let open = app.materials.open;
                if ui.selectable_label(open, app.t("Düzenle", "Edit")).clicked() {
                    app.materials.open = !open;
                }
            });
        });
    });
    if app.materials.open {
        details(app, ui, p, &m);
    }
    if ui.button(app.t("Boyayı kaldır", "Remove paint")).clicked() {
        app.choose_paint(None);
    }
}

fn details(app: &mut App, ui: &mut Ui, p: Paint, m: &Material) {
    if p.id().is_some() {
        let mut name = app.material_name(m);
        if ui.add(TextEdit::singleline(&mut name).char_limit(80).desired_width(f32::INFINITY)).changed() {
            app.change_material(|m| m.name = name);
        }
    }
    ui.horizontal(|ui| {
        let mut c = m.color;
        // A picture has colours of its own.
        if m.texture.is_none() && ui.color_edit_button_srgb(&mut c).changed() {
            app.change_material(|m| m.color = c);
        }
        let mut a = m.alpha as f64 / 2.55;
        let s = Slider::new(&mut a, 0.0..=100.0).fixed_decimals(0).suffix(" %").text(app.t("Opaklık", "Opacity"));
        if ui.add(s).changed() {
            app.change_material(|m| m.alpha = (a * 2.55).round() as u8);
        }
    });
    let Some(t) = &m.texture else {
        if ui.button(app.t("Resim ekle…", "Add a picture…")).clicked() {
            app.ask_picture();
        }
        return;
    };
    ui.weak(format!("{}  {} × {}", t.image.name, t.image.size[0], t.image.size[1]));
    ui.horizontal(|ui| {
        let mut s = t.size;
        let w = length(ui, app.unit, &mut s[0]);
        ui.label("×");
        let h = length(ui, app.unit, &mut s[1]);
        if w || h {
            if !app.materials.uneven {
                let i = h as usize;
                s[1 - i] = t.size[1 - i] * s[i] / t.size[i];
            }
            let s = s.map(|x| x.clamp(1e-3, 1e5));
            app.change_material(|m| m.texture.iter_mut().for_each(|t| t.size = s));
        }
    });
    let mut even = !app.materials.uneven;
    if ui.checkbox(&mut even, app.t("Oranı koru", "Keep the proportions")).changed() {
        app.materials.uneven = !even;
    }
    ui.horizontal(|ui| {
        if ui.button(app.t("Resmi değiştir…", "Replace…")).clicked() {
            app.ask_picture();
        }
        if ui.button(app.t("Resmi kaldır", "Remove picture")).clicked() {
            app.change_material(|m| m.texture = None);
        }
    });
}

/// A length that can be dragged or typed in any unit.
fn length(ui: &mut Ui, unit: Units, v: &mut f64) -> bool {
    let speed = (*v * 0.01).max(1e-4);
    let d = DragValue::new(v).speed(speed).range(1e-3..=1e5).update_while_editing(false);
    ui.add(d.custom_formatter(move |x, _| unit.fmt(x)).custom_parser(move |s| unit.parse(s))).changed()
}
