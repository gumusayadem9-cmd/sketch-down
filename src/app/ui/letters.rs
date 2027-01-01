//! The dialog that asks for 3D text.

use crate::app::App;
use crate::app::tools::letters::{INFO, Letters};
use crate::fonts::{self, Align, Typeface};
use crate::model::Model;
use eframe::egui::{ComboBox, Grid, ScrollArea, TextEdit, Ui};
use std::sync::mpsc::{Receiver, channel};

const MOST_LETTERS: usize = 300;
/// Smaller ones would have details that the modeller takes for one point.
const LEAST_HEIGHT: f64 = 0.002;
const MOST_HEIGHT: f64 = 1000.0;

/// What was asked for last, offered again the next time.
pub struct Lettering {
    pub shown: bool,
    text: String,
    font: Typeface,
    align: Align,
    /// As typed, in the units in use.
    height: String,
    depth: String,
    filled: bool,
    extruded: bool,
    fonts: Vec<Typeface>,
    /// The system's fonts while they are still being looked for.
    coming: Option<Receiver<Vec<Typeface>>>,
    search: String,
    problem: Option<(&'static str, &'static str)>,
    fresh: bool,
}

impl Default for Lettering {
    fn default() -> Self {
        let fonts = fonts::bundled();
        Self {
            shown: false,
            text: String::new(),
            font: fonts[0].clone(),
            align: Align::Left,
            height: String::new(),
            depth: String::new(),
            filled: true,
            extruded: true,
            fonts,
            coming: None,
            search: String::new(),
            problem: None,
            fresh: false,
        }
    }
}

impl Lettering {
    pub fn open(&mut self) {
        (self.shown, self.fresh, self.problem) = (true, true, None);
    }
    fn styles(&self) -> impl Iterator<Item = &Typeface> {
        self.fonts.iter().filter(|f| f.family == self.font.family)
    }
}

impl App {
    pub fn letter_choices(&mut self, ui: &mut Ui) {
        let unit = self.unit;
        let turkish = self.turkish;
        let t = move |tr: &'static str, en: &'static str| if turkish { tr } else { en };
        let l = &mut self.lettering;
        if l.fonts.len() == fonts::bundled().len() && l.coming.is_none() {
            let (send, receive) = channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = send.send(fonts::all());
                ctx.request_repaint();
            });
            l.coming = Some(receive);
        }
        if let Some(all) = l.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            l.fonts = all;
        }
        for (v, usual) in [(&mut l.height, 0.25), (&mut l.depth, 0.05)] {
            if v.is_empty() && l.fresh {
                *v = unit.fmt(usual);
            }
        }

        ui.heading(t("3B metin", "3D text"));
        ui.add_space(4.0);
        let field = TextEdit::multiline(&mut l.text).desired_rows(3).desired_width(330.0).char_limit(MOST_LETTERS);
        let field = ui.add(field.hint_text(t("Metni yaz", "Type the text")));
        if std::mem::take(&mut l.fresh) {
            field.request_focus();
        }
        ui.add_space(4.0);
        Grid::new("letters").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Yazı tipi", "Font"));
            let (fonts, search, font) = (&l.fonts, &mut l.search, &mut l.font);
            ComboBox::from_id_salt("family").width(240.0).selected_text(font.family.clone()).close_behavior(eframe::egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
                ui.add(TextEdit::singleline(search).hint_text(t("Ara", "Search")).desired_width(f32::INFINITY));
                let wanted = search.to_lowercase();
                let mut last = "";
                ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for f in fonts.iter().filter(|f| f.family.to_lowercase().contains(&wanted)) {
                        if f.family != last && ui.selectable_label(f.family == font.family, &f.family).clicked() {
                            *font = f.clone();
                            ui.close();
                        }
                        last = &f.family;
                    }
                });
            });
            ui.end_row();
            ui.label(t("Stil", "Style"));
            let mut font = l.font.clone();
            ComboBox::from_id_salt("style").width(240.0).selected_text(font.style.clone()).show_ui(ui, |ui| {
                for f in l.styles() {
                    ui.selectable_value(&mut font, f.clone(), &f.style);
                }
            });
            l.font = font;
            ui.end_row();
            ui.label(t("Hizalama", "Alignment"));
            ui.horizontal(|ui| {
                for (a, name) in [(Align::Left, t("Sola", "Left")), (Align::Centre, t("Ortaya", "Centre")), (Align::Right, t("Sağa", "Right"))] {
                    ui.selectable_value(&mut l.align, a, name);
                }
            });
            ui.end_row();
            ui.label(t("Harf yüksekliği", "Letter height"));
            ui.add(TextEdit::singleline(&mut l.height).desired_width(110.0));
            ui.end_row();
            ui.checkbox(&mut l.filled, t("Dolu", "Filled"));
            ui.weak(t("Kapalıysa yalnızca çizgiler", "Only outlines when off"));
            ui.end_row();
            ui.add_enabled(l.filled, eframe::egui::Checkbox::new(&mut l.extruded, t("Kalınlık", "Extruded")));
            ui.add_enabled(l.filled && l.extruded, TextEdit::singleline(&mut l.depth).desired_width(110.0));
            ui.end_row();
        });
        if let Some((tr, en)) = l.problem {
            ui.colored_label(eframe::egui::Color32::from_rgb(190, 50, 40), t(tr, en));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(t("Yerleştir", "Place")).clicked() {
                self.make_letters();
            }
            if ui.button(t("Vazgeç", "Cancel")).clicked() {
                self.lettering.shown = false;
            }
        });
    }

    /// Hands what the dialog asks for to the tool that puts it down.
    fn make_letters(&mut self) {
        match self.letters_wanted() {
            Ok(tool) => {
                self.start_tool(&INFO, Box::new(tool));
                self.lettering.shown = false;
            }
            Err(why) => self.lettering.problem = Some(why),
        }
    }
    fn letters_wanted(&self) -> Result<Letters, (&'static str, &'static str)> {
        let l = &self.lettering;
        let size = |s: &str| self.unit.parse(s).filter(|v| (LEAST_HEIGHT..=MOST_HEIGHT).contains(v));
        if l.text.trim().is_empty() {
            return Err(("Önce bir metin yaz.", "Type a text first."));
        }
        let height = size(&l.height).ok_or(("Yükseklik 2 mm ile 1 km arasında olmalı.", "The height has to be between 2 mm and 1 km."))?;
        let depth = match l.filled && l.extruded {
            true => size(&l.depth).ok_or(("Kalınlık 2 mm ile 1 km arasında olmalı.", "The thickness has to be between 2 mm and 1 km."))?,
            false => 0.0,
        };
        let outline = l.font.outline(&l.text, l.align, height).ok_or(("Bu yazı tipi okunamadı.", "This font could not be read."))?;
        let model = Model::letters(&outline, depth, l.filled);
        if model.is_empty() {
            return Err(("Bu yazı tipinde bu harfler yok.", "The font does not have these letters."));
        }
        let name: String = l.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
        Ok(Letters::holding(name, model))
    }

    #[cfg(test)]
    pub fn write_letters(&mut self, text: &str, height: &str, depth: &str) -> bool {
        self.set_tool(&INFO);
        let l = &mut self.lettering;
        (l.text, l.height, l.depth) = (text.into(), height.into(), depth.into());
        self.make_letters();
        !self.lettering.shown
    }
}
