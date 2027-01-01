//! The view on paper: PDF and SVG files with true lines and writing, to scale, and printing.

use super::App;
use super::commands::{Command, command};
use super::exports::{Job, Order};
use crate::export::drawing::{self, Drawing, Placing};
use crate::export::{pdf, stamp, svg};
use crate::fonts::Letters;
use crate::gl::View;
use crate::look::FaceStyle;
use crate::render::Scene;
use eframe::egui::{Align2, Color32, ComboBox, Context, DragValue, FontId, Id, Key, Modal, Modifiers, Pos2, Rect, Slider, Ui, pos2, vec2};
use glam::DVec3;
use std::path::{Path, PathBuf};
use std::sync::Arc;

command!(SHEET, "Çizim (.pdf, .svg)…", "Drawing (.pdf, .svg)…", &[], drawable, |a, _| a.ask_sheet(false));
command!(PRINT, "Yazdır…", "Print…", &[(Modifiers::COMMAND, Key::P)], drawable, |a, _| a.ask_sheet(true));

fn drawable(a: &App) -> bool {
    !a.doc.is_empty()
}

/// Names with width and height in millimetres, upright.
const PAPERS: [(&str, [f64; 2]); 7] = [
    ("A4", [210.0, 297.0]),
    ("A3", [297.0, 420.0]),
    ("A2", [420.0, 594.0]),
    ("A1", [594.0, 841.0]),
    ("A0", [841.0, 1189.0]),
    ("Letter", [215.9, 279.4]),
    ("Tabloid", [279.4, 431.8]),
];
/// Printers leave about this much blank at the borders.
const MARGIN: f64 = 10.0;
/// What a point of the screen measures on paper: outlines half a millimetre, writing 3.4.
const POINT: f64 = 0.25;
const SCALES: [f64; 10] = [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0];
/// Pixels of the picture of the faces for each millimetre, and at most along a side.
const FINE: f64 = 200.0 / 25.4;
const LARGEST: f64 = 6000.0;

/// How the view is put on paper.
#[derive(Clone)]
pub struct Sheet {
    pub open: bool,
    /// The dialog was opened for printing.
    printing: bool,
    pub paper: usize,
    pub landscape: bool,
    /// One to so much; `None` fills the page with what is on the screen.
    pub scale: Option<f64>,
    pub sky: bool,
    /// Factor for the width of lines and the size of writing.
    pub weight: f32,
}

impl Default for Sheet {
    fn default() -> Self {
        Self { open: false, printing: false, paper: 0, landscape: true, scale: None, sky: false, weight: 1.0 }
    }
}

impl Sheet {
    fn size(&self) -> [f64; 2] {
        let [w, h] = PAPERS[self.paper.min(PAPERS.len() - 1)].1;
        if self.landscape { [h, w] } else { [w, h] }
    }
    fn room(&self) -> [f64; 2] {
        self.size().map(|x| x - 2.0 * MARGIN)
    }
}

/// A picture of the faces to go under the lines of a drawing.
pub struct Under {
    pub size: [u32; 2],
    pub view: View,
    pub scale: f32,
}

impl App {
    fn ask_sheet(&mut self, printing: bool) {
        self.cancel();
        let s = &mut self.exports.sheet;
        (s.open, s.printing) = (true, printing);
    }
    pub fn sheet_dialog(&mut self, ctx: &Context) {
        if !self.exports.sheet.open {
            return;
        }
        let r = Modal::new(Id::unique("sheet")).show(ctx, |ui| self.sheet_options(ui));
        if r.should_close() {
            self.exports.sheet.open = false;
        }
    }
    fn sheet_options(&mut self, ui: &mut Ui) {
        let turkish = self.turkish;
        let t = |tr, en| if turkish { tr } else { en };
        let parallel = self.camera.parallel();
        let fits = self.fits_sheet();
        let s = &mut self.exports.sheet;
        if !parallel {
            s.scale = None;
        }
        ui.heading(if s.printing { t("Yazdır", "Print") } else { t("Çizim olarak aktar", "Export a drawing") });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(t("Kâğıt", "Paper"));
            ComboBox::from_id_salt("paper").selected_text(PAPERS[s.paper].0).width(80.0).show_ui(ui, |ui| {
                PAPERS.iter().enumerate().for_each(|(i, p)| _ = ui.selectable_value(&mut s.paper, i, p.0));
            });
            ui.selectable_value(&mut s.landscape, true, t("Yatay", "Landscape"));
            ui.selectable_value(&mut s.landscape, false, t("Dikey", "Portrait"));
        });
        ui.horizontal(|ui| {
            ui.label(t("Ölçek", "Scale"));
            if ui.selectable_label(s.scale.is_none(), t("Sayfaya sığdır", "Fit the page")).clicked() {
                s.scale = None;
            }
            ui.add_enabled_ui(parallel, |ui| {
                if ui.selectable_label(s.scale.is_some(), t("Ölçekli", "To scale")).clicked() && s.scale.is_none() {
                    s.scale = Some(50.0);
                }
                let mut n = s.scale.unwrap_or(50.0);
                ui.add_enabled_ui(s.scale.is_some(), |ui| {
                    if ui.add(DragValue::new(&mut n).range(0.01..=1e6).max_decimals(3).prefix("1:")).changed() {
                        s.scale = Some(n);
                    }
                    ComboBox::from_id_salt("scale").selected_text("").width(18.0).show_ui(ui, |ui| {
                        for k in SCALES {
                            if ui.selectable_label(s.scale == Some(k), format!("1:{k}")).clicked() {
                                s.scale = Some(k);
                            }
                        }
                    });
                });
            });
        });
        if !parallel {
            ui.weak(t("Ölçekli çizim için Kamera menüsünden paralel izdüşümü seç.", "For a drawing to scale choose parallel projection in the Camera menu."));
        } else if !fits {
            ui.colored_label(Color32::from_rgb(190, 90, 0), t("Model bu ölçekte kâğıda sığmıyor.", "The model does not fit on the paper at this scale."));
        }
        ui.add(Slider::new(&mut s.weight, 0.25..=4.0).step_by(0.25).text(t("Çizgi ve yazı boyu", "Size of lines and writing")));
        ui.checkbox(&mut s.sky, t("Arka plan ve gökyüzü", "Background and sky"));
        ui.add_space(8.0);
        let printing = s.printing;
        ui.horizontal(|ui| {
            if printing {
                if ui.button(t("Yazdır", "Print")).on_hover_text(t("PDF görüntüleyicide açılır, oradan yazdırılır", "Opens in the PDF viewer, to be printed from there")).clicked() {
                    self.exports.sheet.open = false;
                    let to = std::env::temp_dir().join(format!("sketch-down-{}.pdf", std::process::id()));
                    self.request_sheet(to, true);
                }
            } else {
                for ext in ["pdf", "svg"] {
                    if ui.button(format!("{} {}…", ext.to_uppercase(), t("kaydet", "save"))).clicked() {
                        let name = format!("{}.{ext}", self.stem());
                        if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() {
                            self.exports.sheet.open = false;
                            self.request_sheet(p, false);
                        }
                    }
                }
            }
            if ui.button(t("Vazgeç", "Cancel")).clicked() {
                self.exports.sheet.open = false;
            }
        });
    }
    /// Whether the model fits at the chosen scale.
    fn fits_sheet(&self) -> bool {
        let (Some(n), Some(b)) = (self.exports.sheet.scale, self.bounds()) else { return true };
        let mid = (b.0 + b.1) * 0.5;
        let reach = |axis: DVec3| crate::camera::corners(b).iter().map(|p| (*p - mid).dot(axis).abs()).fold(0.0, f64::max) * 2000.0 / n;
        let [w, h] = self.exports.sheet.room();
        reach(self.camera.right()) <= w && reach(self.camera.up()) <= h
    }

    fn request_sheet(&mut self, to: PathBuf, print: bool) {
        self.cancel();
        self.exports.job = Some(Job { to, slot: Arc::default(), order: Order::Sheet { print, drawing: None } });
    }

    /// Composes the page, and tells which picture of the faces belongs under its lines.
    pub fn compose(&mut self, scenes: [&Scene; 2]) -> (Drawing, Option<Under>) {
        let s = self.exports.sheet.clone();
        let point = POINT * s.weight as f64;
        let [w, h] = s.room();
        let wide = (self.rect.width() / self.rect.height().max(1.0)) as f64;
        // Filling the page, the picture keeps the proportions of the screen.
        let size = if s.scale.is_some() { [w, h] } else { [w.min(h * wide), h.min(w / wide)] };
        let sheet = Rect::from_min_size(Pos2::ZERO, vec2((size[0] / point) as f32, (size[1] / point) as f32));
        let (screen, camera) = (std::mem::replace(&mut self.rect, sheet), self.camera);
        if let Some(n) = s.scale {
            let c = &mut self.camera;
            c.height = size[1] / 1000.0 * n;
            if let Some((lo, hi)) = self.bounds() {
                let c = &mut self.camera;
                let by = (lo + hi) * 0.5 - c.eye;
                c.eye += c.right() * by.dot(c.right()) + c.up() * by.dot(c.up());
            }
        }
        let [pw, ph] = s.size();
        let corner = [(pw - size[0]) * 0.5, (ph - size[1]) * 0.5];
        let on = Placing { screen: sheet, corner, scale: point };
        let mut view = self.gl_view_in(sheet, 1.0);
        (view.grid, view.axes, view.backdrop, view.lines) = (false, false, s.sky, false);
        let mut marks = drawing::edges(scenes, &self.camera, &view, &on, 1.0);
        let over = stamp::paint(sheet, 1.0, |p| {
            self.paint_signs(p, false);
            self.draw_symbols(p);
            if let Some(n) = s.scale {
                let text = format!("1:{}", (n * 1000.0).round() / 1000.0);
                p.text(pos2(6.0, sheet.bottom() - 6.0), Align2::LEFT_BOTTOM, text, FontId::proportional(13.0), Color32::BLACK);
            }
        });
        drawing::painted(&over.shapes, &on, &mut Letters::new(), &mut marks);

        let style = &view.style;
        let empty = matches!(style.face, FaceStyle::HiddenLine | FaceStyle::Wireframe)
            && view.sun.as_ref().is_none_or(|s| s.shadows.is_none() || style.xray)
            && (!s.sky || !style.sky_on && !style.ground_on || view.eye.w == 0.0)
            // The filling of a cut.
            && scenes.iter().all(|s| s.cut_by.is_empty());
        let under = (!empty).then(|| {
            let k = FINE.min(LARGEST / size[0].max(size[1]));
            let px = size.map(|x| ((x * k).round() as u32).max(1));
            let view = View { size: px.map(|x| x as f32), ..view };
            Under { size: px, scale: (k * point) as f32, view }
        });
        let ground = s.sky.then_some(self.look.style.background).filter(|_| empty);
        (self.rect, self.camera) = (screen, camera);
        let frame = [corner[0], corner[1], size[0], size[1]];
        (Drawing { size: [pw, ph], frame, ground, under: None, marks }, under)
    }
}

/// Writes a page in the format that the file's ending names.
pub fn write(to: &Path, d: &Drawing) -> std::io::Result<()> {
    let vector = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    std::fs::write(to, if vector { svg::write(d) } else { pdf::write(d) })
}

/// Opens a file with the program the system has for it.
pub fn show(p: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(p).spawn().map(drop)
}
