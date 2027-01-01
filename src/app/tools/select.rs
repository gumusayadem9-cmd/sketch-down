//! Clicking, multi-clicking and boxing in a selection; double-clicking opens groups.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Pick;
use crate::app::snap::clip;
use crate::render::Item;
use crate::section::clip_seg;
use eframe::egui::{Color32, CursorIcon, Key, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use std::collections::{HashMap, HashSet};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Seç",
    en: "Select",
    key: Some(Key::Space),
    icon: |i| i.fill(&[(7., 3.), (18., 13.), (12.5, 13.8), (9.5, 19.)]),
    make: || Box::new(Select::default()),
};

#[derive(Default)]
struct Select {
    /// Where the selection rectangle started.
    band: Option<Pos2>,
}

impl Tool for Select {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Tıkla: seç · Çift tıkla: kenarlarıyla · Üç kez tıkla: hepsi · Sürükle: kutu · Ctrl: ekle · Shift: ekle/çıkar · Ctrl+Shift: çıkar",
            "Click: select · Double: with edges · Triple: all connected · Drag: box · Ctrl: add · Shift: toggle · Ctrl+Shift: subtract",
        )
    }
    fn press(&mut self, _: &mut App, e: &Pointer) {
        self.band = Some(e.pos);
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        match self.band.take() {
            Some(from) if e.dragged => band_select(app, from, e),
            Some(_) => click_select(app, e),
            None => {}
        }
    }
    fn cancel(&mut self, _: &mut App) {
        self.band = None;
    }
    fn busy(&self) -> bool {
        self.band.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(from) = self.band {
            let window = e.pos.x > from.x;
            let c = if window { Color32::from_rgb(40, 110, 230) } else { Color32::from_rgb(40, 150, 80) };
            let (r, s) = (Rect::from_two_pos(from, e.pos), Stroke::new(1.0, c));
            p.rect_filled(r, 0.0, c.gamma_multiply(0.10));
            if window {
                p.rect_stroke(r, 0.0, s, StrokeKind::Middle);
            } else {
                let around = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                p.extend(Shape::dashed_line(&around, s, 6.0, 4.0));
            }
        } else {
            app.tint_unit(p, &app.unit_at(e.pos));
        }
        let sign = Pick::of(e.mods).sign();
        if !sign.is_empty() {
            app.label(p, e.pos + vec2(14.0, 10.0), sign);
        }
    }
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Default
    }
}

fn click_select(app: &mut App, e: &Pointer) {
    let how = Pick::of(e.mods);
    let hit = app.item_at(e.pos);
    if e.clicks == 1 && how == Pick::Replace && hit.is_none() && app.doc.depth() > 0 {
        // Clicking outside closes the group.
        app.exit_group();
        return;
    }
    if let (2, Pick::Replace, Some(Item::Inst(i))) = (e.clicks, how, hit) {
        app.open_group(i);
        return;
    }
    if let (2, Pick::Replace, Some(Item::Note(i))) = (e.clicks, how, hit) {
        app.write(i, false);
        return;
    }
    if let (2, Pick::Replace, Some(Item::Section(i))) = (e.clicks, how, hit) {
        app.toggle_cut(i as usize);
        return;
    }
    let mut items = hit.map(|i| app.unit(i)).unwrap_or_default();
    match e.clicks {
        1 => return app.pick(items, how),
        2 => items = with_neighbours(app, items),
        _ => items = app.connected(&items),
    }
    // The first click has already toggled what was clicked; the rest follows it.
    let how = match (how, hit) {
        (Pick::Toggle, Some(i)) if !app.sel.contains(&i) => Pick::Subtract,
        (Pick::Subtract, _) => Pick::Subtract,
        _ => Pick::Add,
    };
    app.pick(items, how);
}

/// Faces with the edges around them, edges with the faces they bound.
fn with_neighbours(app: &App, mut items: HashSet<Item>) -> HashSet<Item> {
    let m = &app.doc.model;
    let ef = m.edge_faces();
    let mut more = HashSet::new();
    for i in &items {
        match *i {
            Item::Face(f) => {
                let seen = m.edges_of_face(f).into_iter().filter(|e| m.edge(*e).is_some_and(|e| app.sees_edge(e)));
                more.extend(seen.map(Item::Edge));
            }
            // The soft edges inside a surface lead nowhere new.
            Item::Edge(e) if m.edge(e).is_some_and(|e| app.sees_edge(e)) => {
                let seen = ef.get(&e).into_iter().flatten().filter(|f| m.face(**f).is_some_and(|f| app.sees_face(f)));
                more.extend(seen.flat_map(|f| app.unit(Item::Face(*f))));
            }
            _ => {}
        }
    }
    items.extend(more);
    items
}

/// Left to right selects what is enclosed, right to left what is touched.
fn band_select(app: &mut App, from: Pos2, e: &Pointer) {
    region_select(app, &Rect::from_two_pos(from, e.pos), e.pos.x > from.x, Pick::of(e.mods));
}

/// An area of the screen; segments are tested against it.
pub trait Region {
    /// Some points of it.
    fn points(&self) -> Vec<Pos2>;
    fn encloses(&self, s: [Pos2; 2]) -> bool;
    fn touches(&self, s: [Pos2; 2]) -> bool;
}

impl Region for Rect {
    fn points(&self) -> Vec<Pos2> {
        vec![self.left_top(), self.right_top(), self.right_bottom(), self.left_bottom()]
    }
    fn encloses(&self, [p, q]: [Pos2; 2]) -> bool {
        self.contains(p) && self.contains(q)
    }
    fn touches(&self, [p, q]: [Pos2; 2]) -> bool {
        clip(*self, p, q).is_some()
    }
}

/// Selects what lies in the region completely, or, unless `window`, also what reaches into it.
pub fn region_select(app: &mut App, r: &impl Region, window: bool, how: Pick) {
    let (m, f) = (&app.doc.model, app.frame());
    let hit = |a, b| {
        let s = app.camera.project_seg(a, b, app.rect);
        s.is_some_and(|s| if window { r.encloses(s) } else { r.touches(s) })
    };
    let whole = |parts: Vec<bool>| if window { !parts.is_empty() && !parts.contains(&false) } else { parts.contains(&true) };
    // What a section hides is neither in the region nor missing from it.
    let cuts = if app.scene.sections.cuts { &app.scene.look.cuts[..] } else { &[] };
    let edges: HashMap<u32, bool> = m
        .edges()
        .filter_map(|(i, e)| clip_seg(f.world(m.v(e.a)), f.world(m.v(e.b)), cuts).map(|(a, b)| (i, hit(a, b))))
        .collect();
    let mut items = HashSet::new();
    // Curves and surfaces count as a whole.
    let mut done = HashSet::new();
    let seen = m.edges().filter(|(_, e)| app.sees_edge(e)).map(|x| Item::Edge(x.0));
    for i in seen.chain(m.faces().filter(|(_, f)| app.sees_face(f)).map(|x| Item::Face(x.0))) {
        if done.contains(&i) {
            continue;
        }
        let unit = match i {
            // Most edges are no curves; looking each of them up would be slow.
            Item::Edge(e) if m.edge(e).is_some_and(|e| e.group == 0) => HashSet::from([i]),
            _ => app.unit(i),
        };
        let of = |i: &Item| match *i {
            Item::Face(f) => m.edges_of_face(f),
            Item::Edge(e) => vec![e],
            _ => vec![],
        };
        if whole(unit.iter().flat_map(of).filter_map(|e| edges.get(&e).copied()).collect()) {
            items.extend(&unit);
        }
        done.extend(unit);
    }
    if !window {
        // The whole region may lie within a face or group.
        items.extend(r.points().into_iter().filter_map(|p| app.surface_at(p)).filter(|i| *i != Item::Outside).flat_map(|i| app.unit(i)));
    }
    // An instance counts like a face: all of its edges, or any.
    let mut insts: HashMap<u32, bool> = HashMap::new();
    for (item, a, b, _) in &app.rest.edges {
        if let Item::Inst(i) = item {
            let h = hit(*a, *b);
            insts.entry(*i).and_modify(|x| *x = if window { *x && h } else { *x || h }).or_insert(h);
        }
    }
    items.extend(insts.into_iter().filter(|x| x.1).map(|x| Item::Inst(x.0)));
    items.extend(app.notes_within(hit, window));
    for s in &app.scene.planes {
        if whole((0..4).map(|i| hit(s.corners[i], s.corners[(i + 1) % 4])).collect()) {
            items.insert(s.item);
        }
    }
    app.pick(items, how);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn band_overlap() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(10., 10.));
        assert!(r.touches([pos2(-5., 5.), pos2(15., 5.)]));
        assert!(r.touches([pos2(2., 2.), pos2(3., 3.)]));
        assert!(!r.touches([pos2(-5., 5.), pos2(5., 25.)]));
        assert!(!r.touches([pos2(20., 0.), pos2(20., 10.)]));
    }
}
