//! Modal dialogs.

use crate::app::App;
use crate::app::files::Pending;
use eframe::egui::{Context, Id, Modal, Ui};

impl App {
    /// A dialog keeps the viewport from being used.
    pub fn modal(&self) -> bool {
        self.pending.is_some() || self.help || self.naming.is_some() || self.exports.image.open || self.exports.sheet.open || self.imports.open() || !self.recovery.left.is_empty()
            || self.units_open || self.rescale.is_some() || self.lettering.shown || self.keys_open.is_some()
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
        self.keys_dialog(ctx);
        if self.help {
            let r = Modal::new(Id::unique("help")).show(ctx, |ui| self.key_list(ui));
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
}
