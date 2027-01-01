//! The solid inspector: lists what keeps a group from being a solid, and shows where.

use super::App;
use super::commands::{Command, command};
use crate::doc::{Fault, FaultKind, Findings};
use eframe::egui::{Color32, Context, Id, Painter, RichText, ScrollArea, Stroke, Window, vec2};
use glam::DVec3;

pub struct Inspector {
    /// The definition examined.
    def: usize,
    found: Findings,
    /// The fault last looked at.
    current: Option<usize>,
    /// The document has changed since.
    pub stale: bool,
}

command!(INSPECT, "Katı denetimi", "Inspect solid", &[], |a| a.inspected().is_some(), |a, _| a.inspect());

fn name(app: &App, k: FaultKind) -> &'static str {
    match k {
        FaultKind::Open => app.t("Açık kenar", "Open edges"),
        FaultKind::Loose => app.t("Yüzeysiz çizgi", "Lines without faces"),
        FaultKind::Crowded => app.t("İkiden çok yüzeyli kenar", "Edges with over two faces"),
        FaultKind::Crossing => app.t("İç içe geçen yüzeyler", "Faces running through others"),
    }
}

#[cfg(test)]
impl Inspector {
    pub fn faults(&self) -> usize {
        self.found.faults.len()
    }
}

impl App {
    /// What the command would examine: the selected group, or without one what is being edited.
    fn inspected(&self) -> Option<usize> {
        match self.sole_inst() {
            Some(i) => self.doc.insts.get(i as usize).map(|x| x.def),
            None => (!self.doc.model.is_empty()).then(|| self.doc.active()),
        }
    }
    pub fn inspect(&mut self) {
        self.cancel();
        self.inspector = self.inspected().and_then(|def| {
            let found = self.doc.inspect(def)?;
            Some(Inspector { def, found, current: None, stale: false })
        });
    }
    /// Examines again after a change. What is no longer here ends the inspection.
    pub fn inspect_again(&mut self) {
        let Some(mut x) = self.inspector.take() else { return };
        if x.stale && !self.tool().busy() {
            let Some(found) = self.doc.inspect(x.def) else { return };
            x = Inspector { found, current: None, stale: false, ..x };
        }
        self.inspector = Some(x);
    }
    pub fn inspector_window(&mut self, ctx: &Context) {
        self.inspect_again();
        let Some(x) = &self.inspector else { return };
        let (mut open, mut go) = (true, None);
        let at = self.rect.left_top() + vec2(14.0, 44.0);
        let window = Window::new(self.t("Katı denetimi", "Solid inspector")).id(Id::unique("inspector"));
        window.open(&mut open).default_pos(at).default_width(250.0).resizable(false).show(ctx, |ui| {
            let f = &x.found;
            if f.solid() {
                ui.label(self.t("Kusur yok: bu bir katı.", "No faults: this is a solid."));
            }
            if f.nested > 0 && (Findings { nested: 0, ..f.clone() }).solid() {
                ui.label(self.t("Kendi yüzeylerinde kusur yok.", "Its own faces have no faults."));
            }
            if f.empty {
                ui.label(self.t("Yüzeyi yok.", "It has no faces."));
            }
            if f.twisted {
                ui.label(self.t("İçi ve dışı ayırt edilemiyor.", "Inside and outside cannot be told apart."));
            }
            if f.nested > 0 {
                ui.label(format!("{}: {}", self.t("İçindeki gruplar (ayrıca denetle)", "Groups inside (inspect separately)"), f.nested));
            }
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (i, fault) in f.faults.iter().enumerate() {
                    let text = format!("{}. {}: {}", i + 1, name(self, fault.kind), fault.lines.len());
                    if ui.selectable_label(x.current == Some(i), text).clicked() {
                        go = Some(i);
                    }
                }
            });
            if !f.faults.is_empty() {
                ui.label(RichText::new(self.t("Göstermek için satıra tıkla", "Click a line to go there")).weak().small());
            }
        });
        if !open {
            self.inspector = None;
        } else if let Some(i) = go {
            self.show_fault(i);
        }
    }
    /// Looks at one fault from the present side.
    pub fn show_fault(&mut self, i: usize) {
        let (f, bounds) = (self.frame(), self.bounds());
        let Some(x) = &mut self.inspector else { return };
        let Some(fault) = x.found.faults.get(i) else { return };
        x.current = Some(i);
        let all = fault.lines.iter().flat_map(|l| [f.world(l.0), f.world(l.1)]);
        let (lo, hi) = all.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, p| (b.0.min(p), b.1.max(p)));
        // With enough around it to recognise the place.
        let whole = bounds.map_or(0.0, |(a, b)| a.distance(b));
        let room = (lo.distance(hi) * 0.5).max(whole * 0.08);
        self.go_to((lo - room, hi + room));
    }
    /// Marks the faults over everything, since many of them are at the back or inside.
    pub fn draw_faults(&self, p: &Painter) {
        let Some(x) = self.inspector.as_ref().filter(|x| !x.stale) else { return };
        let draw = |f: &Fault, width: f32, c: Color32| {
            for (a, b) in &f.lines {
                self.seg(p, *a, *b, Stroke::new(width, c));
            }
        };
        for (i, f) in x.found.faults.iter().enumerate() {
            if x.current != Some(i) {
                draw(f, 3.0, Color32::from_rgb(225, 30, 40));
            }
        }
        if let Some(f) = x.current.and_then(|i| x.found.faults.get(i)) {
            draw(f, 7.0, Color32::WHITE);
            draw(f, 4.5, Color32::from_rgb(225, 30, 40));
        }
    }
    /// Entering a copied group makes a new one of it, which is then the one examined.
    pub fn follow_inspection(&mut self, from: usize) {
        let to = self.doc.active();
        if let Some(x) = self.inspector.as_mut().filter(|x| x.def == from) {
            x.def = to;
        }
    }
}
