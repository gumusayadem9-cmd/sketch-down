//! Modal dialogs.

use crate::app::App;
use crate::app::files::Pending;
use crate::app::tools::TOOLS;
use eframe::egui::{Context, Grid, Id, Modal, ScrollArea, Ui};

impl App {
    pub fn dialogs(&mut self, ctx: &Context) {
        if let Some(p) = self.pending {
            let r = Modal::new(Id::unique("unsaved")).show(ctx, |ui| self.unsaved(ui, p));
            if r.should_close() {
                self.pending = None;
            }
        }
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
                self.perform(p, &ctx);
            }
            if ui.button(self.t("Kaydetme", "Don't save")).clicked() {
                self.perform(p, &ctx);
            }
            if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                self.pending = None;
            }
        });
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        ui.heading(self.t("Kısayollar", "Shortcuts"));
        let room = ui.ctx().content_rect().height() - 140.0;
        ScrollArea::vertical().max_height(room).show(ui, |ui| {
            Grid::new("keys").num_columns(2).spacing([24.0, 5.0]).show(ui, |ui| {
                for t in TOOLS.iter().copied().flatten() {
                    ui.monospace(t.key.map_or("", |k| self.key_name(k)));
                    ui.label(self.t(t.tr, t.en));
                    ui.end_row();
                }
                for (k, tr, en) in [
                    ("→ ← ↑", "X / Y / Z eksenine kilitle", "Lock to X / Y / Z"),
                    ("0-9 Enter", "Tam ölçü gir (2,5 · 250cm · 3;4)", "Exact size (2.5 · 250cm · 3;4)"),
                    ("Ctrl+G", "Grup yap", "Make group"),
                    ("G", "Bileşen yap", "Make component"),
                    ("Ctrl+Shift+G", "Grubu dağıt", "Explode group"),
                    ("Ctrl", "Taşırken, döndürürken, aynalarken kopyala", "Copy while moving, rotating, flipping"),
                    ("5x · /5", "Kopyadan sonra: dizi", "After a copy: array"),
                    ("[1;2;3] · <1;2;3>", "Taşırken: şu noktaya · şu kadar", "While moving: to · by"),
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
        ui.add_space(8.0);
        if ui.button(self.t("Kapat", "Close")).clicked() {
            self.help = false;
        }
    }
}
