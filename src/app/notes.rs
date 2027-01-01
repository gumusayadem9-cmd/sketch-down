//! Guides, dimensions and texts in the view: their writing, picking them, and editing text.
//!
//! Their lines are part of the scene and hidden by what is in front of them. The writing
//! is painted over the picture, upright and always the same size.

use super::App;
use super::commands::{Command, command, toggle};
use super::snap::{Kind, Snap, closest};
use crate::doc::Place;
use crate::note::{MOST_TEXT, Note, What};
use crate::render::{Item, LOST, Scene, Sign};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{
    Align2, Area, Color32, Context, FontId, Galley, Id, Key, Modifiers, Order, Painter, Pos2, Rect, Shape, Stroke, TextEdit, Vec2, pos2, vec2,
};
use eframe::epaint::TextShape;
use glam::DVec3;
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

command!(DELETE_GUIDES, "Kılavuzları sil", "Delete guides", &[], |a| a.doc.has_guides(), |a, _| a.delete_guides());
toggle!(GUIDES, "Kılavuzlar", "Guides", &[], |a| !a.hide_guides, |a, _| a.show_guides(a.hide_guides));
command!(EDIT_TEXT, "Metni düzenle", "Edit text", &[], |a| a.sole_text().is_some(), |a, _| {
    if let Some(i) = a.sole_text() {
        a.write(i, false);
    }
});
command!(MEASURED, "Ölçülen değeri göster", "Show the measured value", &[], App::has_own_text, |a, _| a.measured_again());
command!(ROUND_KIND, "Yarıçap / çap", "Radius / diameter", &[], |a| a.sole_round().is_some(), |a, _| a.switch_round());

const INK: Color32 = Color32::from_rgb(30, 32, 38);
const PICKED: Color32 = Color32::from_rgb(25, 90, 255);
/// Distance of a dimension's text from its line.
const LIFT: f32 = 9.0;

/// Text being edited in the view.
pub struct Writing {
    note: u32,
    text: String,
    /// Just placed: the text belongs to the same undo step.
    fresh: bool,
    /// The field has had the keyboard.
    begun: bool,
}

/// Which writing is not covered, for the view it was found in.
#[derive(Default)]
pub struct Sights {
    of: Option<([u64; 2], crate::camera::Camera, Rect, bool)>,
    seen: [Vec<bool>; 2],
}

/// Writing in its place on the screen.
struct Written {
    galley: Arc<Galley>,
    /// Centre of the text.
    at: Pos2,
    angle: f32,
}

impl Written {
    fn holds(&self, p: Pos2, slack: f32) -> bool {
        let v = p - self.at;
        let (s, c) = self.angle.sin_cos();
        let (x, y) = (v.x * c + v.y * s, v.y * c - v.x * s);
        let half = self.galley.size() * 0.5 + Vec2::splat(slack);
        x.abs() <= half.x && y.abs() <= half.y
    }
}

fn paint_text(p: &Painter, w: &Written, color: Color32) {
    let put = |by: Vec2, c: Color32| {
        let pos = w.at - w.galley.size() * 0.5 + by;
        p.add(TextShape::new(pos, w.galley.clone(), c).with_override_text_color(c).with_angle_and_anchor(w.angle, Align2::CENTER_CENTER));
    };
    // Lines behind it must not make it hard to read.
    for (x, y) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
        put(vec2(x, y), Color32::from_white_alpha(190));
    }
    put(Vec2::ZERO, color);
}

impl App {
    pub fn sees_note(&self, n: &Note) -> bool {
        (self.show_hidden || n.hidden == 0) && self.doc.tags.shows(n.tag) && !(self.hide_guides && n.is_guide())
    }
    /// Adds the notes of the active definition to a scene, or all the others.
    pub fn show_notes(&self, scene: &mut Scene, own: bool) {
        self.doc.visit_notes(&mut |def, i, n, xf, place, look| {
            if place.is_none() != own || self.hide_guides && n.is_guide() || !own && look.off {
                return;
            }
            let owner = match place {
                None => Item::Note(i),
                Some(Place::Inst(i)) => Item::Inst(i as u32),
                Some(Place::Outside) => Item::Outside,
            };
            let n = self.doc.note_placed(def, n);
            if scene.sections.cuts && self.doc.cut_away(def, &n, &xf, &look.cuts) {
                return;
            }
            let before = std::mem::replace(&mut scene.look, look);
            scene.look.hidden &= !own;
            scene.add_note(n, xf, owner, own && self.sel.contains(&owner));
            scene.look = before;
        });
    }

    // ---- writing ------------------------------------------------------------------------

    /// What is written: the measurement, or the text that replaces it, in which `<>` stands for it.
    pub fn sign_text(&self, s: &Sign) -> String {
        let own = s.note.text().unwrap_or_default();
        let length = || {
            let [a, b] = s.note.span()?;
            Some(self.unit.fmt(s.xf.transform_vector3(b - a).length()))
        };
        let value = match &s.note.what {
            What::Linear { .. } => length(),
            What::Round { diameter, .. } => length().map(|l| format!("{} {l}", if *diameter { "Ø" } else { "R" })),
            _ => None,
        };
        match value {
            Some(v) if own.is_empty() => v,
            Some(v) => own.replace("<>", &v),
            None => own.to_owned(),
        }
    }
    fn written(&self, p: &Painter, s: &Sign) -> Option<Written> {
        let galley = p.layout_no_wrap(self.sign_text(s), FontId::proportional(13.5), INK);
        if let What::Screen { at, .. } = &s.note.what {
            let size = galley.size();
            let room = (self.rect.size() - size).max(Vec2::ZERO);
            let at = self.rect.min + vec2((at[0] * self.rect.width()).min(room.x), (at[1] * self.rect.height()).min(room.y)) + size * 0.5;
            return Some(Written { galley, at, angle: 0.0 });
        }
        let at = self.camera.project(s.xf.transform_point3(s.note.text_at()?), self.rect)?;
        let (mut shift, mut angle) = (Vec2::ZERO, 0.0);
        match &s.note.what {
            What::Linear { .. } => {
                let [a, b] = s.note.span()?.map(|q| s.xf.transform_point3(q));
                let [a, b] = self.camera.project_seg(a, b, self.rect)?;
                let d = b - a;
                if d.length() > 1.0 {
                    angle = d.angle();
                    // Never upside down; vertical ones are read from the right.
                    if angle > FRAC_PI_2 - 0.01 {
                        angle -= PI;
                    } else if angle < -FRAC_PI_2 - 0.01 {
                        angle += PI;
                    }
                }
                shift = Vec2::angled(angle - FRAC_PI_2) * LIFT;
            }
            What::Label { leader, off, at: from, .. } if *leader || off.length() > 1e-9 => {
                let from = self.camera.project(s.xf.transform_point3(from.p), self.rect).unwrap_or(at);
                let side = if at.x < from.x { -1.0 } else { 1.0 };
                shift.x = side * (galley.size().x * 0.5 + 5.0);
            }
            What::Round { off, centre, .. } => {
                let from = self.camera.project(s.xf.transform_point3(centre.p), self.rect).unwrap_or(at);
                let outside = s.note.span().is_some_and(|q| off.length() >= q[1].distance(centre.p));
                let side = if at.x < from.x { -1.0 } else { 1.0 };
                shift = if outside { vec2(side * (galley.size().x * 0.5 + 5.0), 0.0) } else { vec2(0.0, -LIFT) };
            }
            _ => {}
        }
        Some(Written { galley, at: at + shift, angle })
    }

    /// Dimension texts, ends of dimension lines, and arrows of leaders.
    pub fn paint_signs(&mut self, p: &Painter, moving: bool) {
        let scenes = [self.scene.clone(), self.rest.clone()];
        if scenes.iter().all(|s| s.signs.is_empty()) {
            return;
        }
        self.look_at_signs(&scenes, moving);
        for (k, scene) in scenes.iter().enumerate() {
            for (i, s) in scene.signs.iter().enumerate() {
                let edited = self.writing.as_ref().is_some_and(|w| s.owner == Item::Note(w.note));
                if edited || !self.sights.seen[k].get(i).copied().unwrap_or(true) {
                    continue;
                }
                let color = match s.owner {
                    _ if s.picked => PICKED,
                    _ if s.note.lost() => Color32::from_rgb(LOST[0], LOST[1], LOST[2]),
                    Item::Outside => Color32::from_gray(150),
                    _ if s.ghost => Color32::from_gray(150),
                    _ => INK,
                };
                self.paint_ends(p, s, color);
                if let Some(w) = self.written(p, s) {
                    paint_text(p, &w, color);
                }
            }
        }
    }
    /// A note that is not in the document yet, in active coordinates.
    pub fn preview_note(&self, p: &Painter, note: Note) {
        let s = Sign { owner: Item::Outside, note, xf: self.doc.xf(), picked: false, ghost: false };
        for [a, b] in s.note.lines() {
            self.seg(p, a, b, Stroke::new(1.3, INK));
        }
        self.paint_ends(p, &s, INK);
        if let Some(w) = self.written(p, &s) {
            paint_text(p, &w, INK);
        }
    }
    fn paint_ends(&self, p: &Painter, s: &Sign, c: Color32) {
        let at = |q: DVec3| self.camera.project(s.xf.transform_point3(q), self.rect);
        let pen = Stroke::new(1.4, c);
        match &s.note.what {
            What::Linear { .. } => {
                let Some([a, b]) = s.note.span().and_then(|[a, b]| Some([at(a)?, at(b)?])) else { return };
                let d = (b - a).normalized();
                let slash = (d + d.rot90()).normalized() * 5.0;
                [a, b].into_iter().for_each(|q| _ = p.line_segment([q - slash, q + slash], pen));
            }
            What::Round { diameter, .. } => {
                let Some([a, b]) = s.note.span().and_then(|[a, b]| Some([at(a)?, at(b)?])) else { return };
                arrow(p, a, b, c);
                if *diameter {
                    arrow(p, b, a, c);
                }
            }
            What::Label { at: a, off, leader: true, .. } if off.length() > 1e-9 => {
                if let (Some(a), Some(b)) = (at(a.p), at(a.p + *off)) {
                    arrow(p, b, a, c);
                }
            }
            What::Point { p: q, .. } => {
                if let Some(q) = at(*q) {
                    let pen = Stroke::new(if s.picked { 2.2 } else { 1.4 }, if s.picked { c } else { Color32::from_rgb(88, 74, 130) });
                    p.line_segment([q - vec2(4.5, 0.0), q + vec2(4.5, 0.0)], pen);
                    p.line_segment([q - vec2(0.0, 4.5), q + vec2(0.0, 4.5)], pen);
                }
            }
            _ => {}
        }
    }
    /// Finds out which writing is covered by the model. That takes a while for a
    /// large model, so it is left as it was while the view moves.
    fn look_at_signs(&mut self, scenes: &[Arc<Scene>; 2], moving: bool) {
        let now = (scenes.each_ref().map(|s| s.rev), self.camera, self.rect, self.look.style.sees_through());
        if self.sights.of == Some(now) || moving && self.sights.of.is_some_and(|o| o.0 == now.0) {
            return;
        }
        let seen = scenes.each_ref().map(|s| {
            let sees = |s: &Sign| {
                let at = match &s.note.what {
                    What::Point { p, .. } => Some(*p),
                    _ => s.note.text_at(),
                };
                at.is_none_or(|p| !self.covers(s.xf.transform_point3(p)))
            };
            s.signs.iter().map(sees).collect()
        });
        self.sights = Sights { of: Some(now), seen };
    }
    /// Whether the model is in front of a world point.
    fn covers(&self, p: DVec3) -> bool {
        if self.look.style.sees_through() {
            return false;
        }
        let (ray, len, slack) = self.camera.sight(p);
        self.raycast(&ray, |_| false).is_some_and(|h| h.t < len - slack)
    }

    /// What a label at the pointer says to begin with: a length, an area, a name or a place.
    pub fn describe(&self, s: &Snap) -> String {
        let (m, f) = (&self.doc.model, self.frame());
        let on_edge = s.kind == Kind::Edge && s.via.guide.is_none();
        match (s.via.owner, s.via.edge, s.via.face) {
            _ if s.kind.point() => {}
            (Some(Item::Inst(i)), _, _) => {
                if let Some(i) = self.doc.insts.get(i as usize) {
                    return self.doc.name(i.def).to_owned();
                }
            }
            (None, Some([a, b]), _) if on_edge => return self.unit.fmt(f.dist(a, b)),
            (None, _, Some(i)) => {
                if let Some(x) = m.face(i) {
                    return self.unit.area(f.area(x.n, m.area(x)));
                }
            }
            _ => {}
        }
        self.place_text(s.p)
    }
    /// Coordinates of an active point, in the lengths of the world.
    pub fn place_text(&self, p: DVec3) -> String {
        let f = self.frame();
        let v = f.guides().inverse().transform_vector3(f.world(p) - f.world(DVec3::ZERO));
        v.to_array().map(|x| self.unit.fmt(x)).join("; ")
    }

    // ---- picking ----------------------------------------------------------------------------

    /// The dimension or text under the pointer, or what it belongs to.
    pub fn sign_at(&self, pos: Pos2) -> Option<Item> {
        let layer = eframe::egui::LayerId::background();
        let p = self.fonts.as_ref().map(|ctx| Painter::new(ctx.clone(), layer, self.rect));
        let mut best: Option<(f32, Item)> = None;
        for (k, scene) in [&self.scene, &self.rest].into_iter().enumerate() {
            for (i, s) in scene.signs.iter().enumerate() {
                if !self.sights.seen[k].get(i).copied().unwrap_or(true) {
                    continue;
                }
                let d = if p.as_ref().and_then(|p| self.written(p, s)).is_some_and(|w| w.holds(pos, 3.0)) {
                    0.0
                } else {
                    let f = |[a, b]: [DVec3; 2]| {
                        let [a, b] = self.camera.project_seg(s.xf.transform_point3(a), s.xf.transform_point3(b), self.rect)?;
                        Some(closest(pos, a, b).distance(pos))
                    };
                    s.note.lines().into_iter().filter_map(f).fold(f32::INFINITY, f32::min)
                };
                if d < 5.0 && best.is_none_or(|b| d < b.0) {
                    best = Some((d, s.owner));
                }
            }
        }
        best.map(|b| b.1)
    }
    /// What the eraser takes: edges, guides, dimensions and texts.
    pub fn rubbed_at(&self, pos: Pos2) -> Option<Item> {
        self.sign_at(pos).or_else(|| self.edge_at(pos)).filter(|i| *i != Item::Outside)
    }
    /// Of the given items the notes that can be moved in space.
    pub fn movable_notes(&self, items: &HashSet<Item>) -> HashSet<u32> {
        let of = |i: &Item| if let Item::Note(i) = i { Some(*i) } else { None };
        let fixed = |i: &u32| self.doc.notes.get(*i as usize).is_none_or(|n| matches!(n.what, What::Screen { .. }));
        items.iter().filter_map(of).filter(|i| !fixed(i)).collect()
    }
    /// Notes with a part in the region, or all of them in it.
    pub fn notes_within(&self, hit: impl Fn(DVec3, DVec3) -> bool, window: bool) -> HashSet<Item> {
        let mut found = HashSet::new();
        for s in &self.scene.signs {
            let Item::Note(_) = s.owner else { continue };
            let at = |q: DVec3| s.xf.transform_point3(q);
            let mut lines = s.note.lines();
            if let What::Point { p, .. } = s.note.what {
                lines.push([p, p]);
            } else if let (true, Some(t)) = (lines.is_empty(), s.note.text_at()) {
                lines.push([t, t]);
            }
            let mut hits = lines.iter().map(|[a, b]| hit(at(*a), at(*b)));
            if !lines.is_empty() && if window { hits.all(|h| h) } else { hits.any(|h| h) } {
                found.insert(s.owner);
            }
        }
        if !window {
            found.extend(self.scene.guides.iter().filter(|g| hit(g.1, g.2)).map(|g| g.0));
        }
        found
    }
    pub fn tint_note(&self, p: &Painter, i: u32, c: Color32) {
        let own = Item::Note(i);
        for (_, a, b) in self.scene.guides.iter().filter(|g| g.0 == own) {
            if let Some(q) = self.camera.project_seg(*a, *b, self.rect) {
                p.line_segment(q, Stroke::new(2.0, c));
            }
        }
        for s in self.scene.signs.iter().filter(|s| s.owner == own) {
            for [a, b] in s.note.lines() {
                if let Some(q) = self.camera.project_seg(s.xf.transform_point3(a), s.xf.transform_point3(b), self.rect) {
                    p.line_segment(q, Stroke::new(2.0, c));
                }
            }
            if let Some(w) = self.written(p, s) {
                let half = w.galley.size() * 0.5 + vec2(4.0, 2.0);
                let (u, v) = (Vec2::angled(w.angle) * half.x, Vec2::angled(w.angle).rot90() * half.y);
                let around = [w.at - u - v, w.at + u - v, w.at + u + v, w.at - u + v, w.at - u - v];
                p.add(Shape::line(around.to_vec(), Stroke::new(1.2, c)));
            }
        }
    }

    // ---- commands -----------------------------------------------------------------------------

    /// Adds a note as one step, showing guides if they were switched off.
    pub fn put_note(&mut self, mut n: Note) -> u32 {
        n.tag = self.current_tag();
        if n.is_guide() {
            self.hide_guides = false;
        }
        self.edit_doc(|d| d.add_note(n))
    }
    fn delete_guides(&mut self) {
        self.cancel();
        if self.doc.has_guides() {
            self.sel.retain(|i| !matches!(i, Item::Note(_)));
            self.edit_doc(|d| d.remove_guides());
        }
    }
    fn show_guides(&mut self, on: bool) {
        self.cancel();
        self.hide_guides = !on;
        if !on {
            let notes = &self.doc.notes;
            self.sel.retain(|i| !matches!(i, Item::Note(i) if notes.get(*i as usize).is_none_or(Note::is_guide)));
        }
        (self.stale, self.stale_rest) = (true, true);
    }
    fn sole_note(&self) -> Option<(u32, &Note)> {
        let mut s = self.sel.iter();
        let (Some(Item::Note(i)), None) = (s.next(), s.next()) else { return None };
        Some((*i, self.doc.notes.get(*i as usize)?))
    }
    fn sole_text(&self) -> Option<u32> {
        self.sole_note().filter(|(_, n)| n.text().is_some()).map(|x| x.0)
    }
    fn sole_round(&self) -> Option<u32> {
        self.sole_note().filter(|(_, n)| matches!(n.what, What::Round { .. })).map(|x| x.0)
    }
    fn has_own_text(&self) -> bool {
        let dim = |n: &Note| matches!(n.what, What::Linear { .. } | What::Round { .. });
        self.sole_note().is_some_and(|(_, n)| dim(n) && n.text() != Some(""))
    }
    fn measured_again(&mut self) {
        if let Some(i) = self.sole_text() {
            self.edit_doc(|d| d.notes[i as usize].set_text(String::new()));
        }
    }
    fn switch_round(&mut self) {
        if let Some(i) = self.sole_round() {
            self.edit_doc(|d| {
                if let What::Round { diameter, .. } = &mut d.notes[i as usize].what {
                    *diameter = !*diameter;
                }
            });
        }
    }

    // ---- editing text ---------------------------------------------------------------------------

    /// Starts editing the text of a note of the active definition.
    pub fn write(&mut self, note: u32, fresh: bool) {
        let Some(n) = self.doc.notes.get(note as usize) else { return };
        let Some(text) = n.text() else { return };
        let mut text = text.to_owned();
        if text.is_empty() && !matches!(n.what, What::Label { .. } | What::Screen { .. }) {
            text = "<>".into();
        }
        self.writing = Some(Writing { note, text, fresh, begun: false });
    }
    /// The note whose text is being edited.
    pub fn writing_note(&self) -> Option<&Note> {
        self.doc.notes.get(self.writing.as_ref()?.note as usize)
    }
    pub fn leave_writing(&mut self) {
        self.writing = None;
    }
    /// The field over the text. Enter starts a new line, and on an empty one it finishes.
    pub fn writing_field(&mut self, ctx: &Context) {
        // The button that is still down would take the keyboard away again when it is released.
        if self.writing.as_ref().is_some_and(|w| !w.begun) && ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            ctx.request_repaint();
            return;
        }
        let Some(mut w) = self.writing.take() else { return };
        let sign = self.scene.signs.iter().find(|s| s.owner == Item::Note(w.note));
        let painter = ctx.layer_painter(eframe::egui::LayerId::background());
        let place = sign.and_then(|s| self.written(&painter, s)).map(|w| w.at - w.galley.size() * 0.5);
        let Some(at) = place else { return };
        let at = pos2(at.x.clamp(self.rect.left(), self.rect.right() - 120.0), at.y.clamp(self.rect.top(), self.rect.bottom() - 40.0));
        let many = sign.is_some_and(|s| matches!(s.note.what, What::Label { .. } | What::Screen { .. }));
        let give_up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let done = Area::new(Id::unique("writing")).order(Order::Foreground).fixed_pos(at - vec2(4.0, 4.0)).show(ctx, |ui| {
            let wide = if many { 220.0 } else { 130.0 };
            let field = if many { TextEdit::multiline(&mut w.text).desired_rows(1) } else { TextEdit::singleline(&mut w.text) };
            let r = field.desired_width(wide).font(FontId::proportional(13.5)).show(ui);
            let (mut state, r) = (r.state, r.response.response);
            if !w.begun {
                r.request_focus();
                let all = CCursorRange::two(CCursor::new(0), CCursor::new(w.text.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), r.id);
                w.begun = true;
                return false;
            }
            r.lost_focus() || many && w.text.ends_with("\n\n") || many && w.text == "\n"
        });
        if give_up {
            return;
        }
        if !done.inner {
            self.writing = Some(w);
            return;
        }
        let mut text = w.text.trim_end().to_owned();
        while text.len() > MOST_TEXT {
            text.pop();
        }
        let (i, measured) = (w.note as usize, !many);
        let Some(n) = self.doc.notes.get(i) else { return };
        if measured && text == "<>" {
            text.clear();
        }
        if n.text() == Some(&text) {
            return;
        }
        if text.is_empty() && !measured {
            // A text without any is none.
            self.edit_doc(|d| d.remove_notes(&HashSet::from([w.note])));
            self.sel.clear();
        } else if w.fresh {
            self.doc.notes[i].set_text(text);
            self.touch();
        } else {
            self.edit_doc(|d| d.notes[i].set_text(text));
        }
    }
}

/// An open arrow at `to`.
fn arrow(p: &Painter, from: Pos2, to: Pos2, c: Color32) {
    let d = (from - to).normalized() * 9.0;
    if d.is_finite() {
        for turn in [0.32f32, -0.32] {
            let (s, k) = turn.sin_cos();
            p.line_segment([to, to + vec2(d.x * k - d.y * s, d.x * s + d.y * k)], Stroke::new(1.4, c));
        }
    }
}

/// Everything about notes that the menus show when one is selected.
pub static CONTEXT: &[&Command] = &[&EDIT_TEXT, &MEASURED, &ROUND_KIND];
