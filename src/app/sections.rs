//! Section planes: picking, showing and changing them. Placing one is a tool of its own.

use super::App;
use super::history::Ongoing;
use super::commands::{Command, Entry, Entry::Cmd, command, toggle};
use super::selection::{Parts, Pick};
use super::snap::closest;
use super::ui::menu;
use crate::render::cut::{ACTIVE, IDLE};
use crate::render::{Item, SELECTED};
use crate::section::Shown;
use eframe::egui::{self, Color32, Context, Id, Key, Modal, Painter, Pos2, Stroke, TextEdit, Ui};
use glam::DVec3;
use std::collections::HashSet;

/// Radius of the disc with a plane's symbol, in points.
const DISC: f32 = 10.0;

/// The dialog in which a plane gets its name.
pub struct Naming {
    plane: usize,
    name: String,
    symbol: String,
    focused: bool,
}

toggle!(PLANES, "Kesit düzlemleri", "Section planes", &[], |a| a.look.sections.planes, |a, _| {
    let on = &mut a.look.sections.planes;
    *on = !*on;
    if !*on {
        // What is not seen must not be acted on.
        a.sel.retain(|i| !matches!(i, Item::Section(_)));
    }
});
toggle!(CUTS, "Kesitler", "Section cuts", &[], |a| a.look.sections.cuts, |a, _| a.look.sections.cuts = !a.look.sections.cuts);
toggle!(FILL, "Kesit dolgusu", "Section fill", &[], |a| a.look.sections.fill, |a, _| a.look.sections.fill = !a.look.sections.fill);

command!(REVERSE, "Kesiti ters çevir", "Reverse section", &[], one, |a, _| a.reverse_section());
command!(ALIGN, "Görünümü hizala", "Align view", &[], one, |a, _| a.face_section());
command!(SLICE, "Kesitten grup oluştur", "Create group from section", &[], one, |a, _| a.group_from_slice());
command!(RENAME, "Yeniden adlandır…", "Rename…", &[], one, |a, _| {
    if let Some(i) = a.sole_section() {
        a.name_section(i);
    }
});
toggle!(CUTTING, "Etkin kesit", "Active cut", &[], cuts, |a, _| {
    if let Some(i) = a.sole_section() {
        a.toggle_cut(i);
    }
});

static MENU: &[Entry] = &[Cmd(&CUTTING), Cmd(&REVERSE), Cmd(&ALIGN), Cmd(&SLICE), Cmd(&RENAME), Entry::Line];

fn one(a: &App) -> bool {
    a.sole_section().is_some()
}
fn cuts(a: &App) -> bool {
    a.sole_section().is_some_and(|i| a.doc.sections.active == Some(i))
}

/// The part of the context menu for a selected plane.
pub fn context(app: &mut App, ui: &mut Ui) {
    if one(app) {
        menu::entries(app, ui, MENU);
    }
}

impl App {
    /// The plane that is the whole selection.
    pub fn sole_section(&self) -> Option<usize> {
        let mut s = self.sel.iter();
        let (Some(Item::Section(i)), None) = (s.next(), s.next()) else { return None };
        Some(*i as usize).filter(|i| *i < self.doc.sections.list.len())
    }
    /// Whether the active section planes hide a world point of the model being edited.
    pub fn cut_away(&self, p: DVec3) -> bool {
        self.scene.sections.cuts && self.scene.look.cuts.iter().any(|pl| crate::section::hides(pl, p))
    }

    /// Whether an active point lies where something was cut off.
    pub fn on_cut(&self, p: DVec3) -> bool {
        let w = self.frame().world(p);
        self.scene.cut_by.iter().chain(&self.rest.cut_by).any(|pl| pl.contains(w))
    }

    // ---- under the pointer ------------------------------------------------------------

    fn own_planes(&self) -> impl Iterator<Item = (u32, &Shown)> {
        self.scene.planes.iter().filter_map(|s| if let Item::Section(i) = s.item { Some((i, s)) } else { None })
    }
    /// The plane whose border or symbol is under the pointer, with the place on it, in the world.
    fn section_under(&self, pos: Pos2) -> Option<(u32, DVec3)> {
        let mut best: Option<(f32, u32, DVec3)> = None;
        for (i, s) in self.own_planes() {
            for k in 0..4 {
                let (a, b) = (s.corners[k], s.corners[(k + 1) % 4]);
                let disc = self.camera.project(a, self.rect).map(|q| (q.distance(pos) - DISC).max(0.0));
                let border = self.camera.project_seg(a, b, self.rect).and_then(|[p, q]| {
                    let on = closest(pos, p, q);
                    let (len, dir) = (a.distance(b), (b - a).normalize_or_zero());
                    let t = self.ray(on).closest_on_line(a, dir)?;
                    Some((on.distance(pos), a + dir * t.clamp(0.0, len)))
                });
                // Symbols are drawn in front of everything, borders are not.
                let border = border.filter(|(d, at)| {
                    let (ray, len, slack) = self.camera.sight(*at);
                    *d < 7.0 && self.raycast(&ray, |_| false).is_none_or(|h| h.t > len - slack)
                });
                for (d, at) in disc.filter(|d| *d <= 0.0).map(|d| (d, a)).into_iter().chain(border) {
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, i, at));
                    }
                }
            }
        }
        best.map(|(_, i, at)| (i, at))
    }
    pub fn section_at(&self, pos: Pos2) -> Option<Item> {
        self.section_under(pos).map(|x| Item::Section(x.0))
    }
    /// Where a plane would be taken hold of, in active coordinates.
    pub fn section_hold(&self, pos: Pos2) -> Option<DVec3> {
        let (i, at) = self.section_under(pos)?;
        (self.sel.is_empty() && self.item_at(pos) == Some(Item::Section(i)) || self.sel.contains(&Item::Section(i)))
            .then(|| self.frame().local(at))
    }

    // ---- showing ------------------------------------------------------------------------

    /// The symbols at the corners of the planes.
    pub fn draw_symbols(&self, p: &Painter) {
        for s in self.rest.planes.iter().chain(&self.scene.planes) {
            let own = matches!(s.item, Item::Section(_));
            let [r, g, b, _] = if self.sel.contains(&s.item) { SELECTED } else if s.cutting { ACTIVE } else { IDLE };
            let fill = Color32::from_rgb(r, g, b).gamma_multiply(if own { 1.0 } else { 0.5 });
            for c in s.corners {
                if let Some(q) = self.camera.project(c, self.rect) {
                    p.circle(q, DISC, fill, Stroke::new(1.0, Color32::WHITE));
                    let font = egui::FontId::proportional(if s.symbol.chars().count() > 1 { 10.0 } else { 13.0 });
                    p.text(q, egui::Align2::CENTER_CENTER, &s.symbol, font, Color32::WHITE);
                }
            }
        }
    }
    pub fn tint_section(&self, p: &Painter, i: u32, c: Color32) {
        for (_, s) in self.own_planes().filter(|x| x.0 == i) {
            for k in 0..4 {
                if let Some(q) = self.camera.project_seg(s.corners[k], s.corners[(k + 1) % 4], self.rect) {
                    p.line_segment(q, Stroke::new(3.0, c));
                }
            }
        }
        // The lines run to the middles of the discs.
        self.draw_symbols(p);
    }

    // ---- changing -----------------------------------------------------------------------

    /// Adds a plane, which cuts from now on, and asks for its name.
    pub fn place_section(&mut self, at: DVec3, n: DVec3) {
        let stem = self.t("Kesit", "Section");
        let tag = self.current_tag();
        let i = self.edit_doc(|d| {
            let i = d.add_section(at, n, stem);
            d.sections.list[i].tag = tag;
            i
        });
        // Placing something that stays out of sight would look like a failure.
        (self.look.sections.planes, self.look.sections.cuts) = (true, true);
        self.pick(HashSet::from([Item::Section(i as u32)]), Pick::Replace);
        self.name_section(i);
        self.ongoing = Some(Ongoing::NewPlane(i));
    }
    fn name_section(&mut self, i: usize) {
        if let Some(s) = self.doc.sections.list.get(i) {
            self.naming = Some(Naming { plane: i, name: s.name.clone(), symbol: s.symbol.clone(), focused: false });
        }
    }
    /// Gives plane `i` a name and a symbol.
    pub fn rename_section(&mut self, i: usize, name: &str, symbol: &str) {
        let (name, symbol) = (name.trim(), symbol.trim());
        let Some(s) = self.doc.sections.list.get(i) else { return };
        // Its first name is part of placing it.
        if name.is_empty() || (&s.name[..], &s.symbol[..]) == (name, symbol) {
            return;
        }
        self.edit_on(Ongoing::NewPlane(i), |d| {
            let s = &mut d.sections.list[i];
            (s.name, s.symbol) = (name.into(), symbol.chars().take(3).collect());
        });
        self.ongoing = None;
    }
    pub fn section_dialog(&mut self, ctx: &Context) {
        let Some(mut n) = self.naming.take() else { return };
        let mut done = None;
        let r = Modal::new(Id::unique("section name")).show(ctx, |ui| {
            ui.heading(self.t("Kesit düzlemi", "Section plane"));
            ui.add_space(6.0);
            egui::Grid::new("section name").num_columns(2).show(ui, |ui| {
                ui.label(self.t("Ad", "Name"));
                let edit = ui.add(TextEdit::singleline(&mut n.name).desired_width(200.0));
                if !std::mem::replace(&mut n.focused, true) {
                    edit.request_focus();
                }
                ui.end_row();
                ui.label(self.t("Simge", "Symbol"));
                ui.add(TextEdit::singleline(&mut n.symbol).desired_width(50.0).char_limit(3));
                ui.end_row();
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Tamam", "OK")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some(true);
                }
                if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done.or(r.should_close().then_some(false)) {
            Some(true) => self.rename_section(n.plane, &n.name, &n.symbol),
            Some(false) => {}
            None => self.naming = Some(n),
        }
    }

    /// Makes a plane the one that cuts in its group, or no plane if it is already.
    pub fn toggle_cut(&mut self, i: usize) {
        self.cancel();
        if i < self.doc.sections.list.len() {
            self.edit_doc(|d| d.sections.active = if d.sections.active == Some(i) { None } else { Some(i) });
        }
    }
    pub fn reverse_section(&mut self) {
        self.cancel();
        if let Some(i) = self.sole_section() {
            self.edit_doc(|d| d.sections.list[i].n *= -1.0);
        }
    }
    /// Looks straight at the cut, from the side that was taken away.
    pub fn face_section(&mut self) {
        let Some(i) = self.sole_section() else { return };
        let d = -self.doc.sections.list[i].placed(&self.doc.xf()).n;
        // Straight up or down the present heading is as good as any.
        let yaw = if d.x.hypot(d.y) > 1e-6 { d.y.atan2(d.x) } else { self.camera.yaw };
        self.view(yaw, d.z.clamp(-1.0, 1.0).asin());
    }
    pub fn group_from_slice(&mut self) {
        self.cancel();
        let Some(i) = self.sole_section() else { return };
        let (before, stem) = (self.doc.clone(), self.t("Kesit grubu", "Section group"));
        match self.doc.group_from_slice(i, stem) {
            Some(g) => {
                self.commit(before);
                self.pick(HashSet::from([Item::Inst(g as u32)]), Pick::Replace);
            }
            None => self.note = self.t("Bu düzlem hiçbir şeyi kesmiyor", "This plane cuts nothing").into(),
        }
    }
    /// The selected planes, for the info panel.
    pub fn section_names(&self) -> Vec<&str> {
        let mut which: Vec<u32> = Parts::of(&self.sel).sections.into_iter().collect();
        which.sort_unstable();
        which.iter().filter_map(|i| self.doc.sections.list.get(*i as usize)).map(|s| &s.name[..]).collect()
    }
}
