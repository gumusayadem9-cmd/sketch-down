//! Opening, saving and exporting.

use super::App;
use super::pages::Tabs;
use super::sketchup::is_skp;
use crate::doc::Doc;
use crate::look::Look;
use crate::units::Units;
use eframe::egui::{self, Ui};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

/// What to do once unsaved changes are dealt with.
#[derive(Clone, PartialEq)]
pub enum Pending {
    New,
    Open,
    File(PathBuf),
    Quit,
}

impl App {
    pub fn load(&mut self, p: PathBuf) {
        if is_skp(&p) {
            let ctx = self.fonts.clone().unwrap_or_default();
            return self.take_skp(p, true, &ctx);
        }
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Doc::from_json(&s)) {
            Ok(m) => {
                self.start_with(m);
                self.settings.opened(&p);
                self.path = Some(p);
            }
            Err(e) => self.note = format!("{}: {e}", self.t("Açılamadı", "Could not open")),
        }
    }
    /// Goes on with another document, as it was last seen.
    pub fn start_with(&mut self, d: Doc) {
        self.reset(d);
        self.fit();
        if let Some(v) = self.doc.last_view.clone() {
            (self.camera, self.look) = (v.camera, v.look);
            self.steady();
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
        self.imports.opened = None;
        self.dirty = false;
        self.recovery.settled();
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
            let from = self.imports.opened.clone().unwrap_or_default();
            let name = from.file_name().map_or("model.skd".into(), |n| n.to_string_lossy());
            let dir = from.parent().filter(|d| d.is_dir()).unwrap_or(std::path::Path::new(""));
            rfd::FileDialog::new().add_filter("sketch-down", &["skd"]).set_directory(dir).set_file_name(name).save_file()
        });
        let Some(path) = path else { return false };
        self.doc.units = Some(self.unit);
        self.doc.last_view = Some(Arc::new(self.present_view(String::new())));
        // Write next to the target first, so a failure cannot destroy the old file.
        // What a link leads to is replaced, not the link.
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        let tmp = real.with_extension("skd.tmp");
        let res = self
            .doc
            .to_json()
            .map_err(std::io::Error::other)
            .and_then(|s| {
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(s.as_bytes())?;
                // Otherwise the new name can outlive a power cut and the content not.
                f.sync_all()
            })
            .and_then(|()| std::fs::rename(&tmp, &real));
        match res {
            Ok(()) => {
                self.note = format!("{}: {}", self.t("Kaydedildi", "Saved"), path.display());
                self.settings.opened(&path);
                self.path = Some(path);
                self.dirty = false;
                self.recovery.settled();
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("Kaydedilemedi", "Could not save"));
                false
            }
        }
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
                if let Some(p) = rfd::FileDialog::new().add_filter("sketch-down, SketchUp", &["skd", "skp"]).pick_file() {
                    self.load(p);
                }
            }
            Pending::File(p) => self.load(p),
            Pending::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// Files opened before.
pub fn recent(app: &mut App, ui: &mut Ui) {
    ui.menu_button(app.t("Son açılanlar", "Recent"), |ui| {
        ui.set_min_width(200.0);
        let list = app.settings.recent.clone();
        if list.is_empty() {
            ui.weak(app.t("Henüz yok", "None yet"));
            return;
        }
        for p in &list {
            let name = p.file_stem().unwrap_or_default().to_string_lossy();
            if ui.add_enabled(p.is_file(), egui::Button::new(&*name)).on_hover_text(p.display().to_string()).clicked() {
                ui.close();
                let ctx = ui.ctx().clone();
                app.request(Pending::File(p.clone()), &ctx);
            }
        }
        ui.separator();
        if ui.button(app.t("Listeyi temizle", "Clear the list")).clicked() {
            app.settings.recent.clear();
            ui.close();
        }
    });
}
