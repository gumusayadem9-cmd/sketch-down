//! Sizes of the selection and the model, all in world units.

use crate::app::App;
use crate::app::selection::Parts;
use crate::app::ui::side::Section;
use eframe::egui::{TextEdit, Ui};

pub static SECTION: Section = Section { tr: "Bilgi", en: "Info", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    instances(app, ui);
    if app.sel.is_empty() {
        ui.weak(app.t("Seçim yok", "Nothing selected"));
    }
    for name in app.section_names() {
        ui.label(format!("{}: {name}", app.t("Kesit düzlemi", "Section plane")));
    }
    let (p, m, f, u) = (Parts::of(&app.sel), &app.doc.model, app.frame(), app.unit);
    if !p.faces.is_empty() {
        let area: f64 = p.faces.iter().filter_map(|&i| m.face(i)).map(|x| f.area(x.n, m.area(x))).sum();
        ui.label(format!("{} {}: {area:.3} m²", p.faces.len(), app.t("yüzey", "faces")));
    }
    if !p.edges.is_empty() {
        let len: f64 = p.edges.iter().filter_map(|&i| m.edge(i)).map(|e| f.dist(m.v(e.a), m.v(e.b))).sum();
        ui.label(format!("{} {}: {}", p.edges.len(), app.t("kenar", "edges"), u.fmt(len)));
    }
    if let Some((a, b)) = app.bounds() {
        let d = b - a;
        ui.add_space(6.0);
        ui.label(app.t("Model boyutu", "Model size"));
        ui.label(format!("X {}\nY {}\nZ {}", u.fmt(d.x), u.fmt(d.y), u.fmt(d.z)));
        if let Some(v) = app.volume {
            ui.label(format!("{}: {v:.3} m³", app.t("Hacim", "Volume")));
        }
    }
}

fn instances(app: &mut App, ui: &mut Ui) {
    let insts: Vec<u32> = Parts::of(&app.sel).insts.into_iter().collect();
    let [i] = insts[..] else {
        if !insts.is_empty() {
            ui.label(format!("{} {}", insts.len(), app.t("grup/bileşen", "groups/components")));
        }
        return;
    };
    let Some(def) = app.doc.insts.get(i as usize).map(|x| x.def) else { return };
    let mut name = app.doc.name(def).to_owned();
    ui.label(if app.doc.is_component(def) { app.t("Bileşen", "Component") } else { app.t("Grup", "Group") });
    if ui.add(TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() {
        app.doc.rename(def, name);
        app.unsaved_change();
        // Repeating the last operation would bring the old name back.
        app.retypable = false;
    }
    let n = app.doc.count(def);
    if n > 1 {
        ui.label(format!("{n} {}", app.t("kopya", "copies")));
    }
}
