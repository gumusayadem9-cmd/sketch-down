//! What is selected: its name, size and properties, and the size of the model. All in world units.

use crate::app::App;
use crate::app::history::Ongoing;
use crate::app::selection::Parts;
use crate::app::ui::side::Section;
use super::{materials, tags};
use crate::note::What;
use crate::render::Item;
use eframe::egui::{TextEdit, Ui};

pub static SECTION: Section = Section { tr: "Öğe Bilgisi", en: "Entity Info", visible: |_| true, show };

fn show(app: &mut App, ui: &mut Ui) {
    if app.sel.is_empty() {
        ui.weak(app.t("Seçim yok", "Nothing selected"));
    } else {
        for name in app.section_names() {
            ui.label(format!("{}: {name}", app.t("Kesit düzlemi", "Section plane")));
        }
        names(app, ui);
        sizes(app, ui);
        if !app.selected_faces().is_empty() {
            materials::sides(app, ui);
        }
        ui.horizontal(|ui| {
            ui.label(app.t("Etiket", "Tag"));
            tags::choose(app, ui);
        });
        switches(app, ui);
    }
    if let Some((a, b)) = app.bounds() {
        let (d, u) = (b - a, app.unit);
        ui.add_space(6.0);
        ui.label(app.t("Model boyutu", "Model size"));
        ui.label(format!("X {}\nY {}\nZ {}", u.fmt(d.x), u.fmt(d.y), u.fmt(d.z)));
        if let Some(v) = app.volume {
            ui.label(format!("{}: {}", app.t("Hacim", "Volume"), u.volume(v)));
        }
    }
}

/// How many of what, and the measures of those.
fn sizes(app: &App, ui: &mut Ui) {
    let (p, m, f, u) = (Parts::of(&app.sel), &app.doc.model, app.frame(), app.unit);
    if !p.faces.is_empty() {
        let area: f64 = p.faces.iter().filter_map(|&i| m.face(i)).map(|x| f.area(x.n, m.area(x))).sum();
        ui.label(format!("{} {}: {}", p.faces.len(), app.t("yüzey", "faces"), u.area(area)));
    }
    if !p.edges.is_empty() {
        let len: f64 = p.edges.iter().filter_map(|&i| m.edge(i)).map(|e| f.dist(m.v(e.a), m.v(e.b))).sum();
        ui.label(format!("{} {}: {}", p.edges.len(), app.t("kenar", "edges"), u.fmt(len)));
        // A circle turned into an ellipse by its group has no one radius.
        let mut groups = p.edges.iter().filter_map(|&i| m.edge(i)).map(|e| e.group);
        let first = groups.next().unwrap_or(0);
        if first > 0
            && groups.all(|g| g == first)
            && let Some((r, _)) = p.edges.iter().next().and_then(|e| m.round(*e))
        {
            let [a, b, c] = r.rim.map(|v| f.dist(v, r.centre));
            if (a - b).abs().max((a - c).abs()) < 1e-6 * (1.0 + a) {
                ui.label(format!("{}: {}", app.t("Yarıçap", "Radius"), u.fmt(a)));
            }
        }
    }
    if let (1, Some(n)) = (p.notes.len(), p.notes.iter().next().and_then(|i| app.doc.notes.get(*i as usize))) {
        ui.label(match n.what {
            What::Line { .. } => app.t("Kılavuz çizgisi", "Guide line"),
            What::Point { .. } => app.t("Kılavuz noktası", "Guide point"),
            What::Linear { .. } | What::Round { .. } => app.t("Ölçü", "Dimension"),
            What::Label { .. } | What::Screen { .. } => app.t("Metin", "Text"),
        });
        if n.lost() {
            ui.weak(app.t("Ölçtüğü şeyle bağı koptu", "No longer follows what it was made for"));
        }
    } else if !p.notes.is_empty() {
        ui.label(format!("{} {}", p.notes.len(), app.t("kılavuz, ölçü ya da metin", "guides, dimensions or texts")));
    }
}

fn switches(app: &mut App, ui: &mut Ui) {
    let sel = app.sel.clone();
    let mut hidden = app.any_hidden(&sel);
    ui.horizontal_wrapped(|ui| {
        if ui.checkbox(&mut hidden, app.t("Gizli", "Hidden")).changed() {
            if hidden { app.hide_selected() } else { app.unhide_selected() }
        }
        if sel.iter().any(|i| matches!(i, Item::Inst(_))) {
            let mut locked = app.any_locked(true);
            if ui.checkbox(&mut locked, app.t("Kilitli", "Locked")).changed() {
                app.lock_selected(locked);
            }
        }
        if sel.iter().any(|i| matches!(i, Item::Edge(_))) {
            let mut soft = !app.can_soften(true);
            if ui.checkbox(&mut soft, app.t("Yumuşak", "Soft")).changed() {
                app.soften_selected(soft);
            }
        }
    });
}

fn names(app: &mut App, ui: &mut Ui) {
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
    let r = ui.add(TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
    if r.gained_focus() {
        app.ongoing = None;
    }
    if r.changed() {
        app.edit_on(Ongoing::Name(def), |d| d.rename(def, name));
    }
    let n = app.doc.count(def);
    if n > 1 {
        ui.label(format!("{n} {}", app.t("kopya", "copies")));
    }
}
