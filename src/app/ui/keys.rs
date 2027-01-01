//! The list of keys in the help, and the dialog that changes them.

use crate::app::App;
use crate::app::commands::{Command, always, command};
use crate::app::shortcuts::{Bound, Changes, Keymap, Stroke, fixed, pressed, refusal};
use eframe::egui::{Align, Button, Color32, Context, Grid, Id, Key, Layout, Modal, RichText, ScrollArea, Sense, StrokeKind, TextEdit, Ui, vec2};

command!(PREFERENCES, "Tercihler: kısayollar…", "Preferences: shortcuts…", &[], always, |a, _| a.keys_open = Some(Chooser::default()));

/// State of the dialog.
#[derive(Default)]
pub struct Chooser {
    search: String,
    /// What is being given a key, by its number in the keymap.
    chosen: Option<usize>,
    /// The place to press a key is to be made ready.
    listen: bool,
    /// A key that already does something else, and waits for a decision.
    taken: Option<Stroke>,
    problem: Option<(&'static str, &'static str)>,
}

impl Chooser {
    fn choose(&mut self, i: usize) {
        (self.chosen, self.listen, self.taken, self.problem) = (Some(i), true, None, None);
    }
}

/// Lower case as for searching, where the two Turkish letters i count as one.
fn plain(s: &str) -> String {
    s.to_lowercase().replace('ı', "i").replace('\u{307}', "")
}

impl App {
    fn heading_of(&self, b: &Bound) -> String {
        if b.under.is_empty() {
            return self.t("Araç çubuğu", "Toolbar").into();
        }
        b.under.iter().map(|m| self.t(m.tr, m.en)).collect::<Vec<_>>().join(" · ")
    }
    fn name_of(&self, i: usize) -> &'static str {
        let (tr, en) = self.keymap.0[i].action.names();
        self.t(tr, en)
    }

    pub fn keys_dialog(&mut self, ctx: &Context) {
        let Some(mut c) = self.keys_open.take() else { return };
        let mut open = true;
        let r = Modal::new(Id::unique("keys")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(self.t("Tercihler: kısayollar", "Preferences: shortcuts"));
            ui.add_space(4.0);
            let hint = self.t("Ara: ad ya da tuş", "Search: a name or a key");
            let search = ui.add(TextEdit::singleline(&mut c.search).hint_text(hint).desired_width(f32::INFINITY));
            if c.chosen.is_none() && ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            ui.add_space(4.0);
            let room = (ui.ctx().content_rect().height() - 330.0).max(120.0);
            ScrollArea::vertical().max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(ui, |ui| self.key_rows(ui, &mut c));
            ui.separator();
            ui.allocate_ui(vec2(ui.available_width(), 86.0), |ui| {
                ui.set_min_height(86.0);
                self.key_choice(ui, &mut c);
            });
            ui.separator();
            ui.horizontal(|ui| {
                let changed = self.keymap.0.iter().any(Bound::changed);
                if ui.add_enabled(changed, Button::new(self.t("Tümünü varsayılana döndür", "Reset all"))).clicked() {
                    self.keymap = Keymap::new(&Changes::new());
                    self.keep_keys();
                    (c.taken, c.problem) = (None, None);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Kapat", "Close")).clicked() {
                        open = false;
                    }
                });
            });
        });
        if open && !r.should_close() {
            self.keys_open = Some(c);
        }
    }

    fn key_rows(&self, ui: &mut Ui, c: &mut Chooser) {
        let wanted = plain(c.search.trim());
        let mut heading = String::new();
        for (i, b) in self.keymap.0.iter().enumerate() {
            let keys = b.strokes.iter().map(|s| self.stroke_name(*s)).collect::<Vec<_>>().join("   ");
            let (name, above) = (self.name_of(i), self.heading_of(b));
            // A key is looked for as a whole: nearly every name has an L.
            let key = b.strokes.iter().any(|s| plain(&self.stroke_name(*s)) == wanted);
            if !wanted.is_empty() && !key && (wanted.chars().count() < 2 || ![name, &above].iter().any(|s| plain(s).contains(&wanted))) {
                continue;
            }
            if above != heading {
                ui.add_space(4.0);
                ui.weak(&above);
                heading = above;
            }
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::click());
            let v = ui.visuals();
            let on = c.chosen == Some(i);
            if on || r.hovered() {
                ui.painter().rect_filled(rect, 3.0, if on { v.selection.bg_fill } else { v.widgets.hovered.weak_bg_fill });
            }
            let color = v.text_color();
            let font = eframe::egui::TextStyle::Body.resolve(ui.style());
            ui.painter().text(rect.left_center() + vec2(8.0, 0.0), eframe::egui::Align2::LEFT_CENTER, name, font.clone(), color);
            let text = if b.changed() { format!("{keys}  •") } else { keys };
            ui.painter().text(rect.right_center() - vec2(8.0, 0.0), eframe::egui::Align2::RIGHT_CENTER, text, font, color);
            r.widget_info(|| eframe::egui::WidgetInfo::selected(eframe::egui::Role::Button, true, on, name));
            if r.clicked() {
                c.choose(i);
            }
        }
        if heading.is_empty() {
            ui.weak(self.t("Böyle bir şey yok", "Nothing like that"));
        }
    }

    /// The keys of what is chosen, and the place to press another.
    fn key_choice(&mut self, ui: &mut Ui, c: &mut Chooser) {
        let Some(i) = c.chosen else {
            ui.weak(self.t("Listeden birini seç, sonra yeni tuşuna bas.", "Choose one from the list, then press its new key."));
            return;
        };
        ui.horizontal(|ui| {
            ui.strong(self.name_of(i));
            for s in self.keymap.0[i].strokes.clone() {
                let name = self.stroke_name(s);
                if fixed(s) {
                    ui.label(name);
                } else if ui.button(format!("{name}  ×")).on_hover_text(self.t("Kaldır", "Remove")).clicked() {
                    self.keymap.0[i].strokes.retain(|x| *x != s);
                    self.keep_keys();
                }
            }
            if self.keymap.0[i].changed() && ui.button(self.t("Varsayılan", "Default")).clicked() {
                self.keymap.reset(i);
                self.keep_keys();
                (c.taken, c.problem) = (None, None);
            }
        });
        self.key_field(ui, c, i);
        if let Some((s, other)) = c.taken.and_then(|s| Some((s, self.keymap.at(s)?))) {
            ui.horizontal(|ui| {
                let text = format!("{} {}: {} ({})", self.stroke_name(s), self.t("başka bir şeyin", "belongs to"), self.name_of(other), self.heading_of(&self.keymap.0[other]));
                ui.colored_label(Color32::from_rgb(190, 90, 0), text);
                if ui.button(self.t("Ondan al", "Take it from that")).clicked() {
                    self.keymap.give(i, s);
                    self.keep_keys();
                    (c.taken, c.listen) = (None, true);
                }
                if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                    (c.taken, c.listen) = (None, true);
                }
            });
        } else if let Some((tr, en)) = c.problem {
            ui.colored_label(Color32::from_rgb(190, 40, 40), self.t(tr, en));
        }
    }
    fn key_field(&mut self, ui: &mut Ui, c: &mut Chooser, i: usize) {
        let (rect, _) = ui.allocate_exact_size(vec2(260.0, 26.0), Sense::hover());
        let r = ui.interact(rect, Id::unique("new key"), Sense::click());
        if std::mem::take(&mut c.listen) || r.clicked() {
            r.request_focus();
        }
        let v = ui.visuals();
        let (edge, text) = if r.has_focus() {
            (v.selection.stroke, self.t("Yeni kısayolun tuşuna bas…", "Press the key for it…"))
        } else {
            (v.widgets.inactive.fg_stroke, self.t("Tuş vermek için buraya tıkla", "Click here to give it a key"))
        };
        ui.painter().rect(rect, 3.0, v.extreme_bg_color, edge, StrokeKind::Inside);
        let text = RichText::new(text).weak();
        ui.put(rect, eframe::egui::Label::new(text).selectable(false));
        if !r.has_focus() {
            return;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(r.id, eframe::egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false });
        });
        // Esc closes the dialog.
        if let Some(s) = pressed(ui.ctx()).filter(|s| s.1 != Key::Escape) {
            self.press_for(c, i, s);
        }
    }
    /// A key was pressed for an action.
    fn press_for(&mut self, c: &mut Chooser, i: usize, s: Stroke) {
        (c.taken, c.problem) = (None, refusal(s));
        if c.problem.is_some() {
            return;
        }
        match self.keymap.at(s) {
            Some(j) if j == i => {}
            Some(_) => c.taken = Some(s),
            None => {
                self.keymap.give(i, s);
                self.keep_keys();
            }
        }
    }

    /// The help: every key there is.
    pub fn key_list(&mut self, ui: &mut Ui) {
        ui.heading(self.t("Kısayollar", "Shortcuts"));
        let room = ui.ctx().content_rect().height() - 140.0;
        let grid = |id| Grid::new(id).num_columns(2).spacing([24.0, 5.0]);
        let with_keys = |tools: bool| {
            let some = self.keymap.0.iter().enumerate().filter(move |(_, b)| b.under.is_empty() == tools && !b.strokes.is_empty());
            some.map(|(i, b)| (b.strokes.iter().map(|s| self.stroke_name(*s)).collect::<Vec<_>>().join(" · "), self.name_of(i)))
        };
        ScrollArea::vertical().max_height(room).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let rows = |ui: &mut Ui, tools| {
                    for (k, name) in with_keys(tools) {
                        ui.monospace(k);
                        ui.label(name);
                        ui.end_row();
                    }
                };
                grid("tool keys").show(ui, |ui| rows(ui, true));
                ui.add_space(28.0);
                grid("keys").show(ui, |ui| {
                    for (k, tr, en) in [
                        ("→ ← ↑", "X / Y / Z eksenine kilitle", "Lock to X / Y / Z"),
                        ("↓", "Son gösterilen kenara paralel / dik", "Parallel / square to the last edge"),
                        ("Shift", "Çizerken yönü tut", "Hold the direction while drawing"),
                        ("0-9 Enter", "Tam ölçü gir (2,5 · 250cm · 3' 6\" · 3;4)", "Exact size (2.5 · 250cm · 3' 6\" · 3;4)"),
                        ("Ctrl", "Taşırken, döndürürken, aynalarken kopyala", "Copy while moving, rotating, flipping"),
                        ("Ctrl +/-", "Daire ve yayların kenar sayısı", "Number of segments of circles and arcs"),
                        ("5x · /5", "Kopyadan sonra: dizi", "After a copy: array"),
                        ("[1;2;3] · <1;2;3>", "Çizerken, taşırken: şu noktaya · şu kadar", "While drawing or moving: to · by"),
                        ("Esc", "İptal", "Cancel"),
                    ] {
                        ui.monospace(k);
                        ui.label(self.t(tr, en));
                        ui.end_row();
                    }
                    rows(ui, false);
                });
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(self.t("Değiştir…", "Change…")).clicked() {
                self.help = false;
                self.keys_open = Some(Chooser::default());
            }
            if ui.button(self.t("Kapat", "Close")).clicked() {
                self.help = false;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn find(app: &App, en: &str) -> usize {
        app.keymap.0.iter().position(|b| b.action.names().1 == en).unwrap()
    }

    #[test]
    fn a_taken_key_is_asked_about() {
        let mut app = App::headless();
        let mut c = Chooser::default();
        let (union, line) = (find(&app, "Union"), find(&app, "Line"));
        c.choose(union);
        app.press_for(&mut c, union, (Modifiers::NONE, Key::L));
        assert_eq!(c.taken, Some((Modifiers::NONE, Key::L)));
        assert!(app.keymap.0[union].strokes.is_empty() && app.settings.keys.is_empty());
        app.press_for(&mut c, union, (Modifiers::NONE, Key::Num5));
        assert!(c.problem.is_some() && c.taken.is_none());
        app.press_for(&mut c, union, (Modifiers::NONE, Key::U));
        assert!(c.problem.is_none() && c.taken.is_none());
        assert_eq!(app.settings.keys.len(), 1);
        // It works, and what had none before does not run where it makes no sense.
        app.keys_typed("u");
        assert!(!app.tool_is(&crate::app::tools::line::INFO));
        app.keys_typed("l");
        assert!(app.tool_is(&crate::app::tools::line::INFO));
        app.keymap.give(line, (Modifiers::NONE, Key::U));
        app.keys_typed(" u");
        assert!(app.tool_is(&crate::app::tools::line::INFO));
    }
}
