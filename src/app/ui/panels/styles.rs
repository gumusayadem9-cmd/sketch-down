//! Face and edge style, and colours.

use crate::app::App;
use crate::app::ui::side::Section;
use crate::app::ui::rows::{PLUS, button, name_field};
use crate::look::{FaceStyle, Named, PRESETS, Rgb, Style};
use eframe::egui::{Color32, Grid, Rect, Sense, Shape, Slider, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::Arc;

pub static SECTION: Section = Section { tr: "Stiller", en: "Styles", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    let mut s = app.look.style;
    let turkish = app.turkish;
    let t = |tr, en| if turkish { tr } else { en };
    ui.horizontal_wrapped(|ui| {
        for (tr, en, style) in PRESETS {
            let (rect, r) = ui.allocate_exact_size(vec2(56.0, 40.0), Sense::click());
            sample(ui, rect, &style, s == style, r.hovered());
            if r.on_hover_text(t(tr, en)).clicked() {
                s = style;
            }
        }
    });

    own(app, ui, &mut s);

    ui.add_space(4.0);
    ui.strong(t("Yüzeyler", "Faces"));
    for (style, name) in [
        (FaceStyle::Wireframe, t("Tel kafes", "Wireframe")),
        (FaceStyle::HiddenLine, t("Gizli çizgi", "Hidden line")),
        (FaceStyle::Shaded, t("Gölgeli", "Shaded")),
        (FaceStyle::Textured, t("Dokulu gölgeli", "Shaded with textures")),
        (FaceStyle::Monochrome, t("Tek renk", "Monochrome")),
    ] {
        ui.radio_value(&mut s.face, style, name);
    }
    // X-ray and back edges show the same thing in different ways.
    if ui.checkbox(&mut s.xray, t("Röntgen (saydam)", "X-ray")).changed() && s.xray {
        s.back_edges = false;
    }

    ui.add_space(4.0);
    ui.strong(t("Kenarlar", "Edges"));
    ui.checkbox(&mut s.edges, t("Kenarlar", "Edges"));
    if ui.checkbox(&mut s.back_edges, t("Arka kenarlar (K)", "Back edges (K)")).changed() && s.back_edges {
        s.xray = false;
    }
    ui.checkbox(&mut s.profiles, t("Dış hatlar", "Profiles"));
    if s.profiles {
        ui.add(Slider::new(&mut s.profile_width, 1.0..=6.0).step_by(0.5).fixed_decimals(1).suffix(" px"));
    }
    ui.checkbox(&mut s.depth_cue, t("Derinlik vurgusu", "Depth cue"));
    ui.checkbox(&mut s.extensions, t("Uzatmalar", "Extensions"));
    if s.extensions {
        ui.add(Slider::new(&mut s.extension, 1.0..=20.0).fixed_decimals(0).suffix(" px"));
    }
    ui.checkbox(&mut s.endpoints, t("Uç noktalar", "Endpoints"));
    ui.checkbox(&mut s.jitter, t("El çizimi", "Jitter"));
    ui.checkbox(&mut s.by_axis, t("Eksen renkleriyle", "Coloured by axis"));

    ui.add_space(4.0);
    ui.strong(t("Renkler", "Colours"));
    Grid::new("style colours").num_columns(2).show(ui, |ui| {
        let mut row = |name: &str, c: &mut Rgb, on: Option<&mut bool>| {
            ui.color_edit_button_srgb(c);
            match on {
                Some(on) => _ = ui.checkbox(on, name),
                None => _ = ui.label(name),
            }
            ui.end_row();
        };
        row(t("Ön yüz", "Front"), &mut s.front, None);
        row(t("Arka yüz", "Back"), &mut s.back, None);
        row(t("Kenar", "Edge"), &mut s.edge, None);
        row(t("Arka plan", "Background"), &mut s.background, None);
        row(t("Gökyüzü", "Sky"), &mut s.sky, Some(&mut s.sky_on));
        row(t("Zemin", "Ground"), &mut s.ground, Some(&mut s.ground_on));
    });

    // Kept with the view, so that choosing a style above does not change the sections.
    ui.add_space(4.0);
    ui.strong(t("Kesitler", "Sections"));
    let mut cut = app.look.sections;
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(&mut cut.color);
        ui.checkbox(&mut cut.fill, t("Dolgu", "Fill"));
    });
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(&mut cut.line);
        ui.add(Slider::new(&mut cut.width, 1.0..=10.0).step_by(0.5).fixed_decimals(1).suffix(" px"));
    });
    app.look.sections = cut;

    if s != app.look.style {
        app.restyle(|old| *old = s);
    }
}

/// The styles kept in the document, and keeping one more.
fn own(app: &mut App, ui: &mut Ui, s: &mut Style) {
    let t = |tr, en| if app.turkish { tr } else { en };
    let id = eframe::egui::Id::unique("style being named");
    let mut naming: Option<(usize, String)> = ui.data(|d| d.get_temp(id));
    enum Act {
        Keep,
        Rename(usize, String),
        Update(usize),
        Delete(usize),
    }
    let (mut act, mut name) = (None, naming.clone());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(t("Bu belgede", "In this document"));
        if button(ui, true, PLUS, t("Şu anki stili belgede sakla", "Keep the present style in the document")) {
            act = Some(Act::Keep);
        }
    });
    for (i, kept) in app.doc.styles.iter().enumerate() {
        if let Some((_, text)) = name.as_mut().filter(|n| n.0 == i) {
            if let Some(done) = name_field(ui, text) {
                act = done.map(|new| Act::Rename(i, new));
                name = None;
            }
            continue;
        }
        let r = ui.horizontal(|ui| {
            let (rect, r) = ui.allocate_exact_size(vec2(36.0, 26.0), Sense::click());
            sample(ui, rect, &kept.style, *s == kept.style, r.hovered());
            r.union(ui.selectable_label(*s == kept.style, &kept.name))
        });
        let r = r.inner;
        if r.double_clicked() {
            name = Some((i, kept.name.clone()));
        } else if r.clicked() {
            *s = kept.style;
        }
        r.context_menu(|ui| {
            if ui.button(t("Şu anki stille güncelle", "Update with the present style")).clicked() {
                act = Some(Act::Update(i));
            }
            if ui.button(t("Yeniden adlandır", "Rename")).clicked() {
                name = Some((i, kept.name.clone()));
            }
            if ui.button(t("Sil", "Delete")).clicked() {
                act = Some(Act::Delete(i));
            }
        });
    }
    if name != naming {
        naming = name;
        ui.data_mut(|d| match naming {
            Some(n) => _ = d.insert_temp(id, n),
            None => d.remove::<(usize, String)>(id),
        });
    }
    let Some(act) = act else { return };
    let (style, stem) = (*s, t("Stil", "Style"));
    app.cancel();
    app.edit_doc(|d| {
        let all = Arc::make_mut(&mut d.styles);
        match act {
            Act::Keep => {
                let name = (1..).map(|k| format!("{stem} {k}")).find(|n| all.iter().all(|s| s.name != *n)).unwrap_or_default();
                all.push(Named { name, style });
            }
            Act::Rename(i, name) => all[i].name = name,
            Act::Update(i) => all[i].style = style,
            Act::Delete(i) => _ = all.remove(i),
        }
    });
}

/// A small box drawn in the style.
fn sample(ui: &Ui, rect: Rect, s: &Style, on: bool, hovered: bool) {
    let p = ui.painter_at(rect);
    let rgb = |c: Rgb| Color32::from_rgb(c[0], c[1], c[2]);
    p.rect_filled(rect, 3.0, rgb(s.background));
    let horizon = rect.top() + rect.height() * 0.45;
    if s.sky_on {
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), horizon)), 3.0, rgb(s.sky));
    }
    if s.ground_on {
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), horizon), rect.max), 3.0, rgb(s.ground));
    }
    let at = |x: f32, y: f32| rect.center() + vec2(x, y);
    let (l, m, r) = (at(-13.0, -4.0), at(1.0, 1.0), at(14.0, -5.0));
    let (top, down) = (at(0.0, -10.0), vec2(0.0, 13.0));
    let line = Stroke::new(1.0, rgb(s.edge));
    let face = |k: f32| if s.face == FaceStyle::HiddenLine { rgb(s.background) } else { rgb(s.front.map(|c| (c as f32 * k) as u8)) };
    p.add(Shape::convex_polygon(vec![l, top, r, m], face(1.0), line));
    p.add(Shape::convex_polygon(vec![l, m, m + down, l + down], face(0.93), line));
    p.add(Shape::convex_polygon(vec![m, r, r + down, m + down], face(0.8), line));
    let frame = if on { Stroke::new(2.0, Color32::from_rgb(40, 110, 230)) } else { Stroke::new(1.0, Color32::from_gray(if hovered { 110 } else { 185 })) };
    p.rect_stroke(rect, 3.0, frame, StrokeKind::Inside);
}
