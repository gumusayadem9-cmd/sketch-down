//! Clicking, multi-clicking and boxing in a selection; double-clicking opens groups.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::render::Item;
use eframe::egui::{Color32, CursorIcon, Key, Painter, Pos2, Rect, Stroke, StrokeKind};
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
            "Tıkla: seç · Çift tıkla: kenarlarıyla · Üç kez tıkla: hepsi · Sürükle: kutu",
            "Click: select · Double: with edges · Triple: all connected · Drag: box",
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
            let c = if e.pos.x > from.x { Color32::from_rgb(40, 110, 230) } else { Color32::from_rgb(40, 150, 80) };
            p.rect(Rect::from_two_pos(from, e.pos), 0.0, c.gamma_multiply(0.10), Stroke::new(1.0, c), StrokeKind::Middle);
        } else if let Some(i) = app.item_at(e.pos) {
            app.tint_item(p, i);
        }
    }
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Default
    }
}

fn click_select(app: &mut App, e: &Pointer) {
    let extend = e.mods.shift || e.mods.command;
    let hit = app.item_at(e.pos);
    if e.clicks == 1 && !extend && hit.is_none() && app.doc.depth() > 0 {
        // Clicking outside closes the group.
        app.exit_group();
        return;
    }
    if e.clicks >= 2 {
        if let (2, Some(Item::Inst(i))) = (e.clicks, hit) {
            app.open_group(i);
        } else if let Some(i) = hit {
            app.sel.insert(i);
            if e.clicks == 2 {
                let m = &app.doc.model;
                match i {
                    Item::Face(f) => app.sel.extend(m.edges_of_face(f).into_iter().map(Item::Edge)),
                    Item::Edge(e) => {
                        app.sel.extend(m.edge_faces().remove(&e).unwrap_or_default().into_iter().map(Item::Face))
                    }
                    Item::Inst(_) | Item::Outside => {}
                }
            } else {
                app.select_connected();
            }
        }
    } else {
        if !extend {
            app.sel.clear();
        }
        if let Some(i) = hit
            && !(extend && app.sel.remove(&i))
        {
            app.sel.insert(i);
        }
    }
    app.stale = true;
}

/// Left to right selects what is enclosed, right to left what is touched.
fn band_select(app: &mut App, from: Pos2, e: &Pointer) {
    let r = Rect::from_two_pos(from, e.pos);
    let window = e.pos.x > from.x;
    if !(e.mods.shift || e.mods.command) {
        app.sel.clear();
    }
    let hit = |s: Option<[Pos2; 2]>| {
        s.is_some_and(|[p, q]| if window { r.contains(p) && r.contains(q) } else { touches(r, p, q) })
    };
    let (m, f) = (&app.doc.model, app.frame());
    let on_screen = |a, b| app.camera.project_seg(a, b, app.rect);
    let edges: HashSet<u32> = m
        .edges()
        .filter(|(_, e)| hit(on_screen(f.world(m.v(e.a)), f.world(m.v(e.b)))))
        .map(|x| x.0)
        .collect();
    // An instance counts like a face: all of its edges, or any.
    let mut insts: HashMap<u32, bool> = HashMap::new();
    for (item, a, b, _) in &app.rest.edges {
        if let Item::Inst(i) = item {
            let h = hit(on_screen(*a, *b));
            insts.entry(*i).and_modify(|x| *x = if window { *x && h } else { *x || h }).or_insert(h);
        }
    }
    let faces: Vec<u32> = m
        .faces()
        .map(|x| x.0)
        .filter(|&f| {
            let mut es = m.edges_of_face(f).into_iter();
            if window { es.all(|e| edges.contains(&e)) } else { es.any(|e| edges.contains(&e)) }
        })
        .collect();
    app.sel.extend(edges.into_iter().map(Item::Edge));
    app.sel.extend(insts.into_iter().filter(|x| x.1).map(|x| Item::Inst(x.0)));
    app.sel.extend(faces.into_iter().map(Item::Face));
    app.stale = true;
}

/// Segment/rectangle overlap (Liang–Barsky).
fn touches(r: Rect, a: Pos2, b: Pos2) -> bool {
    let (mut t0, mut t1, d) = (0.0f32, 1.0f32, b - a);
    for (p, q) in [(-d.x, a.x - r.left()), (d.x, r.right() - a.x), (-d.y, a.y - r.top()), (d.y, r.bottom() - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    t0 <= t1
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn band_overlap() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(10., 10.));
        assert!(touches(r, pos2(-5., 5.), pos2(15., 5.)));
        assert!(touches(r, pos2(2., 2.), pos2(3., 3.)));
        assert!(!touches(r, pos2(-5., 5.), pos2(5., 25.)));
        assert!(!touches(r, pos2(20., 0.), pos2(20., 10.)));
    }
}
