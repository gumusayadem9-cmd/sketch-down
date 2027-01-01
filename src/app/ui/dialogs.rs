//! Modal dialogs.

use crate::app::App;
use crate::app::files::Pending;
use crate::app::tools::TOOLS;
use eframe::egui::{Context, Grid, Id, Modal, ScrollArea, Ui};

impl App {
    /// A dialog keeps the viewport from being used.
    pub fn modal(&self) -> bool {
        self.pending.is_some() || self.help || self.naming.is_some() || self.exports.image.open || self.exports.sheet.open || self.imports.open() || !self.recovery.left.is_empty()
            || self.units_open || self.rescale.is_some() || self.lettering.shown
    }
    pub fn dialogs(&mut self, ctx: &Context) {
        self.writing_field(ctx);
        if let Some(p) = self.pending.clone() {
            let r = Modal::new(Id::unique("unsaved")).show(ctx, |ui| self.unsaved(ui, p));
            if r.should_close() {
                self.pending = None;
            }
        }
        self.image_dialog(ctx);
        self.sheet_dialog(ctx);
        self.import_dialog(ctx);
        self.recovery_dialog(ctx);
        if let Some(k) = self.rescale {
            let r = Modal::new(Id::unique("rescale")).show(ctx, |ui| self.rescaling(ui, k));
            if r.should_close() {
                self.rescale = None;
            }
        }
        if self.units_open {
            let r = Modal::new(Id::unique("units")).show(ctx, |ui| self.unit_choices(ui));
            if r.should_close() {
                self.units_open = false;
            }
        }
        if self.lettering.shown {
            let r = Modal::new(Id::unique("letters")).show(ctx, |ui| self.letter_choices(ui));
            if r.should_close() {
                self.lettering.shown = false;
            }
        }
        self.section_dialog(ctx);
        self.inspector_window(ctx);
        if self.help {
            let r = Modal::new(Id::unique("help")).show(ctx, |ui| self.shortcuts(ui));
            if r.should_close() {
                self.help = false;
            }
        }
    }

    fn unsaved(&mut self, ui: &mut Ui, p: Pending) {
        let ctx = ui.ctx().clone();
        ui.heading(self.t("Kaydedilmemiş değişiklikler var", "You have unsaved changes"));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button(self.t("Kaydet", "Save")).clicked() && self.save(false) {
                self.perform(p.clone(), &ctx);
            }
            if ui.button(self.t("Kaydetme", "Don't save")).clicked() {
                self.perform(p, &ctx);
            }
            if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                self.pending = None;
            }
        });
    }

    fn rescaling(&mut self, ui: &mut Ui, k: f64) {
        let inside = self.doc.depth() > 0;
        ui.heading(if inside {
            self.t("Grup yeniden boyutlandırılsın mı?", "Resize the group?")
        } else {
            self.t("Model yeniden boyutlandırılsın mı?", "Resize the model?")
        });
        ui.label(if !inside {
            self.t("Her şey ölçtüğün uzunluk yazdığın değere gelecek biçimde büyütülür ya da küçültülür.", "Everything is scaled so that the length you measured becomes the one you typed.")
        } else if self.doc.edits_elsewhere() {
            self.t("Yalnızca düzenlediğin bileşen ve bütün kopyaları değişir.", "Only the component you are editing changes, with all of its copies.")
        } else {
            self.t("Yalnızca düzenlediğin grup değişir.", "Only the group you are editing changes.")
        });
        ui.label(format!("{}: × {}", self.t("Oran", "Factor"), format!("{k:.4}").trim_end_matches('0').trim_end_matches('.')));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button(self.t("Boyutlandır", "Resize")).clicked() {
                self.rescale = None;
                self.resize_all(k);
            }
            if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                self.rescale = None;
            }
        });
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        ui.heading(self.t("Kısayollar", "Shortcuts"));
        let room = ui.ctx().content_rect().height() - 140.0;
        let grid = |id| Grid::new(id).num_columns(2).spacing([24.0, 5.0]);
        ScrollArea::vertical().max_height(room).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                grid("tool keys").show(ui, |ui| {
                    for t in TOOLS.iter().copied().flatten() {
                        ui.monospace(t.key.map_or("", |k| self.key_name(k)));
                        ui.label(self.t(t.tr, t.en));
                        ui.end_row();
                    }
                });
                ui.add_space(28.0);
                grid("keys").show(ui, |ui| {
                    for (k, tr, en) in [
                        ("→ ← ↑", "X / Y / Z eksenine kilitle", "Lock to X / Y / Z"),
                        ("Aşağı ok", "Son gösterilen kenara paralel / dik", "Parallel / square to the last edge"),
                        ("Shift", "Çizerken yönü tut", "Hold the direction while drawing"),
                        ("Shift+Boşluk", "Kementle seç", "Lasso select"),
                        ("Ctrl+T", "Seçimi kaldır", "Select none"),
                        ("0-9 Enter", "Tam ölçü gir (2,5 · 250cm · 3' 6\" · 3;4)", "Exact size (2.5 · 250cm · 3' 6\" · 3;4)"),
                        ("Ctrl+G", "Grup yap", "Make group"),
                        ("G", "Bileşen yap", "Make component"),
                        ("Ctrl+Shift+G", "Grubu dağıt", "Explode group"),
                        ("Ctrl", "Taşırken, döndürürken, aynalarken kopyala", "Copy while moving, rotating, flipping"),
                        ("5x · /5", "Kopyadan sonra: dizi", "After a copy: array"),
                        ("[1;2;3] · <1;2;3>", "Çizerken, taşırken: şu noktaya · şu kadar", "While drawing or moving: to · by"),
                        ("Ctrl+X / C / V", "Kes / kopyala / yapıştır", "Cut / copy / paste"),
                        ("Shift+Z", "Tümünü göster", "Zoom extents"),
                        ("K", "Arka kenarlar", "Back edges"),
                        ("Page Up / Down", "Önceki / sonraki sahne", "Previous / next scene"),
                        ("Esc", "İptal", "Cancel"),
                    ] {
                        ui.monospace(k);
                        ui.label(self.t(tr, en));
                        ui.end_row();
                    }
                });
            });
        });
        ui.add_space(8.0);
        if ui.button(self.t("Kapat", "Close")).clicked() {
            self.help = false;
        }
    }
}
