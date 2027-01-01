//! Opening SketchUp files and importing them, and what is said about them afterwards.

use super::App;
use super::imports::{Stage, Work};
use crate::doc::Doc;
use crate::import::skp::{Loss, Report, worker};
use crate::units::{Unit, Units};
use eframe::egui::{self, Color32, Context, Id, Modal, ScrollArea};
use std::path::{Path, PathBuf};

pub fn is_skp(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("skp"))
}

impl App {
    /// Reads a SketchUp file, as the document to go on with or as a group in this one.
    pub fn take_skp(&mut self, path: PathBuf, open: bool, ctx: &Context) {
        self.cancel();
        let p = path.clone();
        let work = Work::start(ctx, move |progress| worker::read_file(&p, progress));
        self.imports.begin(path, Stage::Skp(work, open));
    }
    /// Puts what was read where it was wanted.
    pub(super) fn place_skp(&mut self, doc: Doc, path: &Path, open: bool) {
        if open {
            self.start_with(doc);
            self.imports.opened = Some(path.with_extension("skd"));
            self.note = self.t("Yeni belge olarak açıldı; .skp dosyası değişmez", "Opened as a new document; the .skp file stays as it is").into();
        } else {
            self.place_import(doc, path.file_stem().unwrap_or_default().to_string_lossy().trim());
        }
    }

    pub(super) fn skp_failed(&mut self, name: &str) -> Option<Stage> {
        let why = self.t(
            "dosya bozuk ya da okunamayan bir biçimde; SketchUp'ta başka bir sürümle kaydetmek yardımcı olabilir",
            "the file is damaged or in a form that cannot be read; saving it as another version in SketchUp may help",
        );
        self.note = format!("{}: {name} — {why}", self.t("Açılamadı", "Could not open"));
        None
    }

    /// Whether the report stays open.
    pub(super) fn skp_report(&self, ctx: &Context, name: &str, r: &Report, open: bool) -> bool {
        let t = |tr, en| self.t(tr, en);
        let m = Modal::new(Id::unique("import")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(name);
            ui.weak(format!("SketchUp {}", r.version));
            ui.add_space(6.0);
            let counts = [
                (r.faces, "yüzey", "faces"),
                (r.edges, "kenar", "edges"),
                (r.groups, "grup", "groups"),
                (r.components, "bileşen", "components"),
                (r.materials, "malzeme", "materials"),
                (r.tags, "etiket", "tags"),
                (r.notes, "kılavuz, ölçü ve yazı", "guides, dimensions and texts"),
                (r.sections, "kesit düzlemi", "section planes"),
                (if open { r.scenes } else { 0 }, "sahne", "scenes"),
            ];
            let counts: Vec<String> = counts.iter().filter(|c| c.0 > 0).map(|(n, tr, en)| format!("{n} {}", t(tr, en))).collect();
            ui.label(counts.join(", "));
            if r.old() {
                ui.add_space(6.0);
                ui.colored_label(
                    Color32::from_rgb(170, 80, 0),
                    t(
                        "Bu dosya SketchUp 2020 ya da daha eski bir sürümle kaydedilmiş. Bu biçimde bazı parçalar hiçbir belirti vermeden eksik kalabilir; modeli aslıyla karşılaştırın.",
                        "This file was saved by SketchUp 2020 or an older version. With this format, parts can be missing without any sign of it; compare the model with the original.",
                    ),
                );
            }
            if let Some(d) = r.moved {
                ui.add_space(6.0);
                ui.label(format!("{} ({})", t("Çok uzaktaydı, başlangıç noktasına taşındı", "It was very far away and was moved to the origin"), Units::of(Unit::M).fmt(d)));
            }
            let mut lines: Vec<String> = r.lost.iter().map(|(l, n)| format!("{n} × {}", self.skp_loss(*l))).collect();
            if !open && r.scenes > 0 {
                lines.push(format!("{} × {}", r.scenes, t("sahne: yalnızca dosya açılınca gelir", "scene: these come along only when the file is opened")));
            }
            if !lines.is_empty() {
                ui.add_space(6.0);
                ui.strong(t("Alınmayanlar ve değişenler", "Left out or changed"));
                ScrollArea::vertical().max_height(180.0).show(ui, |ui| lines.iter().for_each(|l| _ = ui.label(l)));
            }
            ui.add_space(8.0);
            ui.button(t("Tamam", "OK")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter))
        });
        !m.inner && !m.should_close()
    }
    fn skp_loss(&self, l: Loss) -> &'static str {
        let (tr, en) = match l {
            Loss::Torn => ("dosya bozuk: bozuk yerden sonrası eksik", "file is damaged: what comes after that place is missing"),
            Loss::Unread => ("sahnedeki nesne okunamadı", "thing in the scene that could not be read"),
            Loss::Faces => ("bozuk yüzey", "damaged face"),
            Loss::Edges => ("bozuk kenar", "damaged edge"),
            Loss::Missing => ("içeriği dosyada olmayan grup", "group whose content is not in the file"),
            Loss::Nested => ("kendini içeren ya da çok derin iç içe grup", "group within itself or nested too deeply"),
            Loss::Flat => ("sıfıra ölçeklenmiş grup", "group scaled to nothing"),
            Loss::Notes => ("kılavuz, çap/yarıçap ölçüsü, serbest çizgi ya da yazı", "guide, dimension of a circle, loose polyline or text"),
            Loss::Materials => ("malzeme yalnızca renk oldu (çok fazla malzeme)", "material became a plain colour (too many of them)"),
            Loss::Textures => ("malzemenin resmi okunamadı, rengi kaldı", "picture of a material could not be read, its colour stays"),
            Loss::Warped => ("yüzeyde perspektifli ya da yansıtılmış doku yaklaşık", "face with a picture in perspective or projected, which is approximate"),
            Loss::Backs => ("yüzeyin arkasındaki ayrı malzeme", "different material on the back of a face"),
            Loss::Bent => ("tam düz olmayan yüzey üçgenlere bölündü", "face a little out of plane, split into triangles"),
            Loss::Names => ("bileşen kopyasının kendi adı", "name of a single copy of a component"),
            Loss::SectionStates => ("kesit düzlemi kapalı geldi (eski dosyada hangisinin kestiği okunamıyor)", "section plane switched off (which one cuts cannot be read from older files)"),
            Loss::Rolled => ("yana yatık kamera düzeltildi", "camera tilted sideways was levelled"),
            Loss::Dynamic => ("dinamik bileşen son haliyle kaldı", "dynamic component stays as it is now"),
            Loss::Scenes => ("sahne okunamadı", "scene that could not be read"),
        };
        self.t(tr, en)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::tests::grouped;

    #[test]
    fn opened_it_is_a_new_document_and_imported_a_group() {
        let mut a = App::headless();
        a.place_skp(grouped(true), Path::new("/x/ev.skp"), false);
        assert_eq!((a.doc.insts.len(), a.undo.len(), a.dirty), (1, 1, true));
        assert_eq!(a.doc.name(a.doc.insts[0].def), "ev");
        a.place_skp(grouped(true), Path::new("/x/ev.skp"), true);
        assert_eq!((a.doc.insts.len(), a.undo.len(), a.dirty, a.path.is_none()), (1, 0, false, true));
        assert_eq!(a.imports.opened.as_deref(), Some(Path::new("/x/ev.skd")));
        // The name is for that document only.
        a.start_with(Doc::default());
        assert!(a.imports.opened.is_none());
    }

    #[test]
    fn a_file_that_cannot_be_read_leaves_everything_as_it_was() {
        let mut a = App::headless();
        a.doc = grouped(true);
        a.take_file("/nowhere/ev.SKP".into(), &Context::default());
        assert!(a.modal());
        assert!(is_skp(Path::new("a.Skp")) && !is_skp(Path::new("skp")));
        assert_eq!(a.doc.insts.len(), 1);
    }
}
