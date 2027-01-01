//! Writing the model for other programs, and pictures of it.

use super::App;
use super::commands::{Command, Entry, Menu, command};
use super::selection::Parts;
use crate::export::{self, Files, all_closed, dae, dxf, glb, obj, stl};
use crate::gl::View;
use crate::render::Scene;
use eframe::egui::{self, Context, DragValue, Id, Modal, Painter, Rect, Slider, Ui, vec2};
use eframe::egui_glow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Dae,
    Obj,
    Glb,
    Stl,
    Dxf,
}

impl Format {
    fn ending(self) -> &'static str {
        match self {
            Self::Dae => "dae",
            Self::Obj => "obj",
            Self::Glb => "glb",
            Self::Stl => "stl",
            Self::Dxf => "dxf",
        }
    }
}

command!(DAE, "COLLADA (.dae)…", "COLLADA (.dae)…", &[], exportable, |a, _| a.ask_export(Format::Dae));
command!(OBJ, "OBJ + MTL…", "OBJ + MTL…", &[], exportable, |a, _| a.ask_export(Format::Obj));
command!(GLB, "glTF (.glb)…", "glTF (.glb)…", &[], exportable, |a, _| a.ask_export(Format::Glb));
command!(STL, "STL (3B baskı)…", "STL (3D printing)…", &[], exportable, |a, _| a.ask_export(Format::Stl));
command!(DXF, "DXF (CAD)…", "DXF (CAD)…", &[], exportable, |a, _| a.ask_export(Format::Dxf));
command!(IMAGE, "Görüntü (.png)…", "Picture (.png)…", &[], |a| !a.doc.is_empty(), |a, _| a.exports.image.open = true);
static SELECTED: Command = Command {
    tr: "Yalnız seçili olanlar",
    en: "Selection only",
    keys: &[],
    enabled: |_| true,
    on: Some(|a| a.exports.selected),
    run: |a, _| a.exports.selected = !a.exports.selected,
};
pub static MENU: Menu = Menu {
    tr: "Dışa aktar",
    en: "Export",
    entries: &[
        Entry::Cmd(&IMAGE),
        Entry::Line,
        Entry::Cmd(&DAE),
        Entry::Cmd(&OBJ),
        Entry::Cmd(&GLB),
        Entry::Cmd(&STL),
        Entry::Cmd(&DXF),
        Entry::Line,
        Entry::Cmd(&SELECTED),
    ],
};

fn exportable(a: &App) -> bool {
    if a.exports.selected { !a.sel.is_empty() } else { !a.doc.is_empty() }
}

#[derive(Default)]
pub struct Exports {
    /// Write only what is selected.
    pub selected: bool,
    pub image: ImageDialog,
}

/// How a picture is to be made. The height follows the width and the view.
pub struct ImageDialog {
    pub open: bool,
    /// 0 until the dialog was open once.
    pub width: u32,
    pub height: u32,
    pub clear: bool,
    pub lines: f32,
    /// Where to write the picture that the next frame draws, and the picture once it is drawn.
    job: Option<(PathBuf, Arc<Mutex<Option<Shot>>>)>,
}
type Shot = Result<([u32; 2], Vec<u8>), String>;

impl Default for ImageDialog {
    fn default() -> Self {
        Self { open: false, width: 0, height: 0, clear: false, lines: 1.0, job: None }
    }
}

const SIDES: std::ops::RangeInclusive<u32> = 16..=8192;

impl App {
    /// The name proposed for a file made from the document.
    fn stem(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map_or("model".into(), |s| s.to_string_lossy().into_owned())
    }
    fn ask_export(&mut self, format: Format) {
        self.cancel();
        let ext = format.ending();
        let name = format!("{}.{ext}", self.stem());
        if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() {
            self.export_to(&p, format);
        }
    }
    pub fn export_to(&mut self, p: &Path, format: Format) {
        let clip;
        let mut tree = if self.exports.selected {
            let s = Parts::of(&self.sel);
            clip = self.doc.copy(&s.faces, &s.edges, &s.insts);
            clip.content().tree()
        } else {
            self.doc.tree()
        };
        if self.exports.selected {
            tree.at = self.doc.xf();
        }
        let stem = p.file_stem().unwrap_or_default().to_string_lossy();
        let plain = |main| Files { main, beside: vec![] };
        let files = match format {
            Format::Dae => dae::write(&tree, &stem),
            Format::Obj => obj::write(&tree, &stem),
            Format::Glb => plain(glb::write(&tree)),
            Format::Stl => plain(stl::write(&tree)),
            Format::Dxf => plain(dxf::write(&tree, self.unit.base())),
        };
        let open = format == Format::Stl && !all_closed(&tree);
        let warning = if open { self.t(" — kapalı olmayan parçalar var, baskıda sorun çıkabilir", " — some parts are not closed, which may not print") } else { "" };
        self.note = match write(p, &files) {
            Ok(()) => format!("{}: {}{warning}", self.t("Dışa aktarıldı", "Exported"), p.display()),
            Err(e) => format!("{}: {e}", self.t("Dışa aktarılamadı", "Could not export")),
        };
    }

    // ---- pictures ------------------------------------------------------------------

    pub fn image_dialog(&mut self, ctx: &Context) {
        self.finish_shot(ctx);
        if !self.exports.image.open {
            return;
        }
        let r = Modal::new(Id::unique("image")).show(ctx, |ui| self.image_options(ui));
        if r.should_close() {
            self.exports.image.open = false;
        }
    }
    fn image_options(&mut self, ui: &mut Ui) {
        let ratio = self.rect.height().max(1.0) / self.rect.width().max(1.0);
        let turkish = self.turkish;
        let t = |tr, en| if turkish { tr } else { en };
        let d = &mut self.exports.image;
        let follow = |w: u32, k: f32| ((w as f32 * k).round() as u32).clamp(*SIDES.start(), *SIDES.end());
        if d.width == 0 {
            d.width = 1920;
        }
        // The view may have changed since.
        d.height = follow(d.width, ratio);
        ui.heading(t("Görüntü olarak aktar", "Export a picture"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(t("Boyut", "Size"));
            ui.add(DragValue::new(&mut d.width).range(SIDES).suffix(" px"));
            ui.label("×");
            if ui.add(DragValue::new(&mut d.height).range(SIDES).suffix(" px")).changed() {
                d.width = follow(d.height, 1.0 / ratio);
            }
        });
        ui.horizontal(|ui| {
            for w in [1280, 1920, 3840] {
                if ui.selectable_label(d.width == w, w.to_string()).clicked() {
                    d.width = w;
                }
            }
            let own = (self.rect.width() * ui.ctx().pixels_per_point()) as u32;
            if ui.selectable_label(d.width == own, t("Ekrandaki", "As on screen")).clicked() {
                d.width = own;
            }
        });
        ui.add(Slider::new(&mut d.lines, 0.25..=4.0).step_by(0.25).text(t("Çizgi kalınlığı", "Line width")));
        ui.checkbox(&mut d.clear, t("Saydam arka plan", "Transparent background"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(t("Kaydet…", "Save…")).clicked() {
                let name = format!("{}.png", self.stem());
                if let Some(p) = rfd::FileDialog::new().add_filter("png", &["png"]).set_file_name(name).save_file() {
                    self.exports.image.open = false;
                    self.request_shot(p);
                }
            }
            if ui.button(t("Vazgeç", "Cancel")).clicked() {
                self.exports.image.open = false;
            }
        });
    }
    /// The next frame draws the picture, since only then OpenGL is at hand.
    pub fn request_shot(&mut self, to: PathBuf) {
        self.cancel();
        self.exports.image.job = Some((to, Arc::default()));
    }
    /// Draws a requested picture, without the marks that belong to working on the model.
    pub fn take_shot(&mut self, p: &Painter, ctx: &Context) {
        let d = &self.exports.image;
        let (Some((_, slot)), Some(renderer)) = (&d.job, self.renderer.clone()) else { return };
        let (slot, size) = (slot.clone(), [d.width, d.height]);
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
        let (lines, clear) = (d.lines, d.clear);
        let sel = std::mem::take(&mut self.sel);
        let hidden = std::mem::take(&mut self.show_hidden);
        self.stale_rest |= hidden;
        self.rebuild();
        let scale = rect.height() / self.rect.height().max(1.0) * lines;
        let view = View { grid: false, axes: false, backdrop: !clear, ..self.gl_view_in(rect, 1.0) };
        let scenes: [Arc<Scene>; 2] = [self.scene.clone(), self.rest.clone()];
        (self.sel, self.show_hidden, self.stale, self.stale_rest) = (sel, hidden, true, hidden);
        p.add(egui::PaintCallback {
            rect: self.rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                if let (Ok(mut r), Ok(mut slot)) = (renderer.lock(), slot.lock())
                    && slot.is_none()
                {
                    let px = r.shoot(painter.gl(), [&scenes[0], &scenes[1]], &view, scale, painter.intermediate_fbo());
                    *slot = Some(px.map(|px| (size, px)));
                }
            })),
        });
        ctx.request_repaint();
    }
    fn finish_shot(&mut self, _: &Context) {
        let Some((to, slot)) = &self.exports.image.job else { return };
        let Some(shot) = slot.lock().ok().and_then(|mut s| s.take()) else { return };
        let done = shot.and_then(|([w, h], px)| {
            let picture = image::RgbaImage::from_raw(w, h, px).ok_or("size")?;
            picture.save_with_format(to, image::ImageFormat::Png).map_err(|e| e.to_string())
        });
        self.note = match done {
            Ok(()) => format!("{}: {}", self.t("Dışa aktarıldı", "Exported"), to.display()),
            Err(e) => format!("{}: {e}", self.t("Dışa aktarılamadı", "Could not export")),
        };
        self.exports.image.job = None;
    }
}

fn write(p: &Path, f: &export::Files) -> std::io::Result<()> {
    std::fs::write(p, &f.main)?;
    let dir = p.parent().unwrap_or(Path::new(""));
    for (name, data) in &f.beside {
        let to = dir.join(name);
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::write(to, data)?;
    }
    Ok(())
}
