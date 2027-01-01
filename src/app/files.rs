//! Opening, saving and exporting.

use super::App;
use super::pages::Tabs;
use crate::doc::Doc;
use crate::export;
use crate::look::Look;
use crate::units::Units;
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

/// What to do once unsaved changes are dealt with.
#[derive(Clone, Copy, PartialEq)]
pub enum Pending {
    New,
    Open,
    Quit,
}

impl App {
    pub fn load(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Doc::from_json(&s)) {
            Ok(m) => {
                self.reset(m);
                self.path = Some(p);
                self.fit();
                if let Some(v) = self.doc.last_view.clone() {
                    (self.camera, self.look) = (v.camera, v.look);
                    self.steady();
                }
            }
            Err(e) => self.note = format!("{}: {e}", self.t("Açılamadı", "Could not open")),
        }
    }
    fn reset(&mut self, d: Doc) {
        self.cancel();
        self.doc = d;
        self.unit = Units { comma: self.turkish, ..self.doc.units.unwrap_or(self.settings.unit) };
        self.reframe();
        self.undo.clear();
        self.redo.clear();
        self.path = None;
        self.dirty = false;
        self.forget_views();
        self.tabs = Tabs::default();
        self.inspector = None;
        self.look = Look { style: self.settings.style, ..Look::default() };
    }
    pub fn save(&mut self, ask: bool) -> bool {
        // Never write a half-finished preview.
        self.cancel();
        let path = if ask { None } else { self.path.clone() };
        let path = path.or_else(|| {
            rfd::FileDialog::new().add_filter("sketch-down", &["skd"]).set_file_name("model.skd").save_file()
        });
        let Some(path) = path else { return false };
        self.doc.units = Some(self.unit);
        self.doc.last_view = Some(Arc::new(self.present_view(String::new())));
        // Write next to the target first, so a failure cannot destroy the old file.
        let tmp = path.with_extension("skd.tmp");
        let res = self
            .doc
            .to_json()
            .map_err(std::io::Error::other)
            .and_then(|s| std::fs::write(&tmp, s))
            .and_then(|()| std::fs::rename(&tmp, &path));
        match res {
            Ok(()) => {
                self.note = format!("{}: {}", self.t("Kaydedildi", "Saved"), path.display());
                self.path = Some(path);
                self.dirty = false;
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("Kaydedilemedi", "Could not save"));
                false
            }
        }
    }
    pub fn export(&mut self, ext: &'static str) {
        self.cancel();
        let name = format!("model.{ext}");
        let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() else { return };
        let res = if ext == "stl" {
            std::fs::write(&p, export::stl(&self.doc.flat()))
        } else {
            let mtl = p.with_extension("mtl");
            let name = mtl.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let painted = self.doc.painted();
            let parts: Vec<_> = painted.iter().map(|(m, xf)| (&**m, *xf)).collect();
            let (o, m) = export::obj(&parts, &name);
            std::fs::write(&p, o).and_then(|()| std::fs::write(mtl, m))
        };
        self.note = match res {
            Ok(()) => format!("{}: {}", self.t("Dışa aktarıldı", "Exported"), p.display()),
            Err(e) => format!("{}: {e}", self.t("Dışa aktarılamadı", "Could not export")),
        };
    }
    /// Asks about unsaved changes first.
    pub fn request(&mut self, p: Pending, ctx: &egui::Context) {
        if self.dirty { self.pending = Some(p) } else { self.perform(p, ctx) }
    }
    pub fn perform(&mut self, p: Pending, ctx: &egui::Context) {
        self.pending = None;
        match p {
            Pending::New => self.reset(Doc::default()),
            Pending::Open => {
                if let Some(p) = rfd::FileDialog::new().add_filter("sketch-down", &["skd"]).pick_file() {
                    self.load(p);
                }
            }
            Pending::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}
