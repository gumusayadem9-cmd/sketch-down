//! Bringing in other programs' files: read on a thread of its own, then asked about units,
//! then built on a thread, then placed in the model as one group and reported on.

use super::App;
use super::commands::{Command, command};
use super::files::Pending;
use super::sketchup::is_skp;
use crate::doc::Doc;
use crate::import::build::{Options, Report, build};
use crate::import::skp;
use crate::import::{self, Kind, Progress, Raw, Trouble, Up};
use crate::render::Item;
use crate::units::{Unit, Units};
use eframe::egui::{self, Align2, Color32, Context, FontId, Id, Modal, ProgressBar, Ui};
use glam::DVec3;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

command!(IMPORT, "İçe aktar…", "Import…", &[], |a| !a.modal(), |a, ctx| {
    let endings = [&["skp"][..], &Kind::ENDINGS].concat();
    if let Some(p) = rfd::FileDialog::new().add_filter("SKP, DAE, OBJ, STL, DXF, GLB", &endings).pick_file() {
        a.import(p, ctx);
    }
});

/// More faces than this make working slow.
const MANY: usize = 50_000;

const UNITS: [(&str, &str, f64); 5] = [("mm", "mm", 0.001), ("cm", "cm", 0.01), ("m", "m", 1.0), ("inç", "inch", 0.0254), ("fit", "feet", 0.3048)];

/// What a thread gives back, and how far it is.
pub(super) struct Work<T> {
    progress: Arc<Progress>,
    result: Receiver<Result<T, Trouble>>,
}

impl<T: Send + 'static> Work<T> {
    pub(super) fn start(ctx: &Context, f: impl FnOnce(&Progress) -> Result<T, Trouble> + Send + 'static) -> Self {
        let progress = Arc::new(Progress::default());
        let (send, result) = channel();
        let (p, ctx) = (progress.clone(), ctx.clone());
        // Without a thread the channel closes, which is noticed below.
        _ = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
            let r = f(&p);
            _ = send.send(r);
            ctx.request_repaint();
        });
        Self { progress, result }
    }
    fn poll(&self) -> Option<Result<T, Trouble>> {
        match self.result.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Trouble::Unreadable)),
        }
    }
}

pub(super) struct Choice {
    raw: Raw,
    /// Extent in the file's units.
    size: DVec3,
    options: Options,
}

pub(super) enum Stage {
    Reading(Work<(Raw, DVec3)>),
    Choosing(Box<Choice>),
    Building(Work<(Doc, Report)>, Vec<(String, usize)>),
    Done(Report, Vec<(String, usize)>),
    /// A SketchUp file, and whether it becomes the document.
    Skp(Work<(Doc, skp::Report)>, bool),
    SkpDone(skp::Report, bool),
}

#[derive(Default)]
pub struct Imports {
    now: Option<(PathBuf, Stage)>,
    /// The unit chosen last for files that do not name theirs.
    unit: Option<f64>,
    /// What to call the document when it is saved, if it came from another program's file.
    pub opened: Option<PathBuf>,
}

impl Imports {
    pub(super) fn begin(&mut self, path: PathBuf, stage: Stage) {
        self.now = Some((path, stage));
    }
    pub fn open(&self) -> bool {
        self.now.is_some()
    }
}

impl App {
    /// Starts to read a file; the dialogs take it from there.
    pub fn import(&mut self, path: PathBuf, ctx: &Context) {
        if is_skp(&path) {
            return self.take_skp(path, false, ctx);
        }
        self.cancel();
        let p = path.clone();
        let work = Work::start(ctx, move |progress| {
            let raw = import::read_file(&p, progress)?;
            let (lo, hi) = raw.extent()?;
            Ok((raw, hi - lo))
        });
        self.imports.now = Some((path, Stage::Reading(work)));
    }

    pub fn import_dialog(&mut self, ctx: &Context) {
        let Some((path, stage)) = self.imports.now.take() else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let next = match stage {
            Stage::Reading(w) => match w.poll() {
                Some(Ok((raw, size))) => {
                    let choice = self.propose(&path, raw, size);
                    Some(Stage::Choosing(Box::new(choice)))
                }
                Some(Err(e)) => self.import_failed(&name, e),
                None => self.waiting(ctx, &name, &w.progress).then_some(Stage::Reading(w)),
            },
            Stage::Choosing(c) => self.choosing(ctx, &name, *c),
            Stage::Building(w, skipped) => match w.poll() {
                Some(Ok((doc, report))) => {
                    self.place_import(doc, path.file_stem().unwrap_or_default().to_string_lossy().trim());
                    Some(Stage::Done(report, skipped))
                }
                Some(Err(e)) => self.import_failed(&name, e),
                None => self.waiting(ctx, &name, &w.progress).then_some(Stage::Building(w, skipped)),
            },
            Stage::Done(report, skipped) => self.reported(ctx, &name, &report, &skipped).then_some(Stage::Done(report, skipped)),
            Stage::Skp(w, open) => match w.poll() {
                Some(Ok((doc, report))) => {
                    self.place_skp(doc, &path, open);
                    Some(Stage::SkpDone(report, open))
                }
                Some(Err(Trouble::Damaged)) => self.skp_failed(&name),
                Some(Err(e)) => self.import_failed(&name, e),
                None => self.waiting(ctx, &name, &w.progress).then_some(Stage::Skp(w, open)),
            },
            Stage::SkpDone(r, open) => self.skp_report(ctx, &name, &r, open).then_some(Stage::SkpDone(r, open)),
        };
        self.imports.now = next.map(|s| (path, s));
    }

    fn import_failed(&mut self, name: &str, e: Trouble) -> Option<Stage> {
        let why = match e {
            Trouble::Cancelled => return None,
            Trouble::Damaged => self.t("dosya bozuk ya da bu biçimde değil", "the file is damaged or of another kind"),
            Trouble::TooLarge => self.t("dosya çok büyük", "the file is too large"),
            Trouble::Unreadable => self.t("dosya okunamadı", "the file could not be read"),
            Trouble::TooSlow => self.t("okunması çok uzun sürdü", "reading it took too long"),
            Trouble::Empty => self.t("içinde alınabilecek bir şey yok", "there is nothing in it that can be used"),
        };
        self.note = format!("{}: {name} — {why}", self.t("İçe aktarılamadı", "Could not import"));
        None
    }
    fn propose(&self, path: &Path, raw: Raw, size: DVec3) -> Choice {
        let usual = match Kind::of(path) {
            Some(Kind::Stl) => 0.001,
            Some(Kind::Dxf) => self.unit.base().scale(),
            _ => 1.0,
        };
        let options = Options { unit: raw.unit.or(self.imports.unit).unwrap_or(usual), up: raw.up, merge: true, soften: !raw.edges_known };
        Choice { raw, size, options }
    }

    /// Whether to go on waiting.
    fn waiting(&self, ctx: &Context, name: &str, p: &Progress) -> bool {
        ctx.request_repaint_after(Duration::from_millis(60));
        let r = Modal::new(Id::unique("import")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading(name);
            ui.add_space(8.0);
            ui.add(ProgressBar::new(p.share()).show_percentage());
            ui.add_space(8.0);
            ui.button(self.t("Vazgeç", "Cancel")).clicked()
        });
        // A click beside it is easily made and should not throw work away.
        let stop = r.inner || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if stop {
            p.cancel();
        }
        !stop
    }

    fn choosing(&mut self, ctx: &Context, name: &str, mut c: Choice) -> Option<Stage> {
        let r = Modal::new(Id::unique("import")).show(ctx, |ui| self.import_options(ui, name, &mut c));
        if r.inner == Some(true) {
            if c.raw.unit.is_none() {
                self.imports.unit = Some(c.options.unit);
            }
            let skipped = c.raw.skipped.iter().map(|(n, k)| (n.clone(), *k)).collect();
            let work = Work::start(ctx, move |p| build(c.raw, &c.options, p));
            return Some(Stage::Building(work, skipped));
        }
        (r.inner.is_none() && !r.should_close()).then(|| Stage::Choosing(Box::new(c)))
    }
    /// True to go ahead, false to give up.
    fn import_options(&self, ui: &mut Ui, name: &str, c: &mut Choice) -> Option<bool> {
        let t = |tr, en| self.t(tr, en);
        ui.set_width(360.0);
        ui.heading(name);
        let faces = c.raw.face_count();
        ui.label(format!("{faces} {}", t("yüzey", "faces")));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(t("Dosyadaki birim", "Unit in the file"));
            for (tr, en, k) in UNITS {
                ui.selectable_value(&mut c.options.unit, k, t(tr, en));
            }
        });
        let note = match c.raw.unit {
            Some(u) => {
                let known = UNITS.iter().find(|x| x.2 == u);
                let unit = known.map_or_else(|| format!("{u} m"), |x| t(x.0, x.1).to_owned());
                format!("{}: {unit}", t("Dosyaya göre", "According to the file"))
            }
            None => t("Dosyada birim yazmıyor; boyuta bakarak seçin.", "The file does not say; choose by the size below.").into(),
        };
        ui.weak(note);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t("Yukarı ekseni", "Up axis"));
            for (up, name) in [(Up::Z, "Z"), (Up::Y, "Y"), (Up::X, "X")] {
                ui.selectable_value(&mut c.options.up, up, name);
            }
        });
        ui.add_space(4.0);
        let s = c.size * c.options.unit;
        let s = match c.options.up {
            Up::Z => s,
            Up::Y => DVec3::new(s.x, s.z, s.y),
            Up::X => DVec3::new(s.y, s.z, s.x),
        };
        let fmt = |v: f64| if v >= 1000.0 { Units::of(Unit::M).fmt(v) } else { self.unit.fmt(v) };
        ui.label(format!("{}: {} × {} × {}", t("Boyut", "Size"), fmt(s.x), fmt(s.y), fmt(s.z)));
        ui.add_space(8.0);
        ui.checkbox(&mut c.options.merge, t("Aynı düzlemdeki yüzeyleri birleştir", "Join coplanar faces"));
        ui.checkbox(&mut c.options.soften, t("Hafif açılı kenarları yumuşat", "Soften edges at small angles"));
        if faces > MANY {
            ui.add_space(4.0);
            ui.colored_label(Color32::from_rgb(170, 80, 0), t("Çok ayrıntılı bir dosya; çalışmak yavaşlayabilir.", "A very detailed file; working may become slow."));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let go = ui.button(t("İçe aktar", "Import")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
            let stop = ui.button(t("Vazgeç", "Cancel")).clicked();
            go.then_some(true).or(stop.then_some(false))
        })
        .inner
    }

    /// Adds what was imported as one group, in one undoable step, and shows it.
    pub fn place_import(&mut self, from: Doc, name: &str) {
        let empty = self.doc.is_empty();
        let out = self.doc.xf().inverse();
        let i = self.edit_doc(|d| {
            let i = d.bring_in(from, name);
            d.insts[i as usize].xf = out;
            i
        });
        self.sel = [Item::Inst(i)].into();
        if empty { self.fit() } else { self.zoom_selection() }
    }

    /// Whether the report stays open.
    fn reported(&self, ctx: &Context, name: &str, r: &Report, skipped: &[(String, usize)]) -> bool {
        let t = |tr, en| self.t(tr, en);
        let m = Modal::new(Id::unique("import")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(name);
            ui.add_space(6.0);
            ui.label(format!("{} {}, {} {}, {} {}", r.faces, t("yüzey", "faces"), r.edges, t("kenar", "edges"), r.groups, t("grup ve bileşen", "groups and components")));
            let mut line = |n: usize, tr, en| {
                if n > 0 {
                    ui.label(format!("{n} {}", t(tr, en)));
                }
            };
            line(r.closed, "kapalı parça", "closed parts");
            line(r.joined, "yüzey komşusuyla birleştirildi", "faces were joined with a neighbour");
            line(r.turned, "yüzeyin önü arkası düzeltildi", "faces were turned to face outward");
            line(r.dropped, "alansız ya da yinelenen yüzey atıldı", "faces without area or given twice were dropped");
            line(r.pictures_refused, "resim okunamadı", "pictures could not be read");
            if let Some(d) = r.moved {
                ui.label(format!("{} ({})", t("Çok uzaktaydı, başlangıç noktasına taşındı", "It was very far away and was moved to the origin"), Units::of(Unit::M).fmt(d)));
            }
            if !skipped.is_empty() {
                ui.add_space(6.0);
                ui.strong(t("Alınmayanlar", "Left out"));
                egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                    for (what, n) in skipped {
                        ui.label(format!("{n} × {}", if self.turkish { skipped_tr(what) } else { what }));
                    }
                });
            }
            ui.add_space(8.0);
            ui.button(t("Tamam", "OK")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter))
        });
        !m.inner && !m.should_close()
    }

    // ---- files dragged onto the window ------------------------------------------------

    pub fn dropped(&mut self, ctx: &Context) {
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let area = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            p.rect_filled(area, 0.0, Color32::from_black_alpha(110));
            let text = self.t("Açmak ya da içe aktarmak için bırakın", "Drop to open or import");
            p.text(area.center(), Align2::CENTER_CENTER, text, FontId::proportional(24.0), Color32::WHITE);
        }
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let Some(first) = files.into_iter().next() else { return };
        self.take_file(first, ctx);
    }
    /// Opens, imports or paints with a file, depending on what it is.
    pub fn take_file(&mut self, p: PathBuf, ctx: &Context) {
        if self.modal() {
            return;
        }
        let ending = p.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        match &ending[..] {
            "skd" => self.request(Pending::File(p), ctx),
            // Into an empty document it is opened, as there is nothing to lose.
            "skp" if self.doc.is_empty() && !self.dirty => self.take_skp(p, true, ctx),
            "skp" => self.take_skp(p, false, ctx),
            "png" | "jpg" | "jpeg" => self.picture_material(&p),
            _ if Kind::of(&p).is_some() => self.import(p, ctx),
            _ => self.note = self.t("Bu tür dosya açılamıyor", "Files of this kind cannot be opened").into(),
        }
    }
}

/// Names the readers give to what they leave out.
fn skipped_tr(what: &str) -> &str {
    match what {
        "damaged faces" => "bozuk yüzey",
        "damaged meshes" => "bozuk parça",
        "missing pictures" => "bulunamayan resim",
        "missing material library" => "bulunamayan malzeme dosyası",
        "missing blocks" => "bulunamayan blok",
        "hidden layers" => "gizli katmandaki nesne",
        "compressed meshes" => "sıkıştırılmış parça",
        "too deeply nested" => "çok derin iç içe grup",
        "animated parts" => "hareketli parça",
        "free-form curves and surfaces" => "serbest eğri ve yüzey",
        "geometry that is not a mesh" => "yüzeylerden oluşmayan parça",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drives the dialogs' stages without showing them.
    fn finish(a: &mut App, unit: f64) -> Report {
        let (path, stage) = a.imports.now.take().unwrap();
        let Stage::Reading(w) = stage else { panic!() };
        let (raw, size) = w.result.recv().unwrap().unwrap();
        let mut c = a.propose(&path, raw, size);
        c.options.unit = unit;
        let (doc, r) = build(c.raw, &c.options, &Progress::default()).unwrap();
        a.place_import(doc, "parça");
        r
    }

    #[test]
    fn an_import_is_one_group_and_one_undo_step() {
        let (d, _) = crate::export::tests::sample();
        let p = std::env::temp_dir().join(format!("sketch-down-import-{}.STL", std::process::id()));
        std::fs::write(&p, crate::export::stl::write(&d.tree())).unwrap();
        let mut a = App::headless();
        a.take_file(p.clone(), &Context::default());
        assert!(a.modal());
        assert_eq!(finish(&mut a, 0.001).closed, 5);
        assert_eq!((a.doc.insts.len(), a.sel.len(), a.undo.len(), a.dirty), (1, 1, 1, true));
        assert!(a.doc.model.is_empty());
        a.step(true);
        assert!(a.doc.is_empty());
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn into_an_open_group_it_lands_where_it_says() {
        let mut a = App::headless();
        a.doc = crate::doc::tests::grouped(true);
        a.doc.insts[0].xf = glam::DAffine3::from_translation(DVec3::new(5., 0., 0.));
        a.open_group(0);
        let p = Path::new("x.obj");
        let raw = import::read(Kind::Obj, b"v 1 0 0\nv 2 0 0\nv 2 0 -1\nf 1 2 3", &import::Beside::new(p), &Progress::default()).unwrap();
        let c = a.propose(p, raw, DVec3::ONE);
        a.place_import(build(c.raw, &c.options, &Progress::default()).unwrap().0, "x");
        let i = a.doc.insts.last().unwrap();
        let world = a.doc.xf() * i.xf;
        assert!(world.abs_diff_eq(glam::DAffine3::IDENTITY, 1e-9));
    }

    #[test]
    fn a_dropped_picture_is_a_new_material() {
        let p = std::env::temp_dir().join(format!("sketch-down-çam-{}.png", std::process::id()));
        std::fs::write(&p, &crate::material::stock::get(1).unwrap().texture.as_ref().unwrap().image.bytes).unwrap();
        let mut a = App::headless();
        let before = a.color;
        a.take_file(p.clone(), &Context::default());
        std::fs::remove_file(&p).unwrap();
        let m = a.doc.material(a.color.unwrap().id().unwrap()).unwrap();
        assert!(m.name.starts_with("sketch-down-çam") && m.texture.is_some() && a.color != before);
        a.step(true);
        assert_eq!(a.doc.materials.iter().count(), 0);
    }

    #[test]
    fn strange_files_are_refused_kindly() {
        let mut a = App::headless();
        a.take_file("x.exe".into(), &Context::default());
        assert!(!a.modal() && !a.note.is_empty());
        a.import("nowhere.dxf".into(), &Context::default());
        let (_, Stage::Reading(w)) = a.imports.now.take().unwrap() else { panic!() };
        assert_eq!(w.result.recv().unwrap().err(), Some(Trouble::Unreadable));
    }
}
