//! Painting faces and closed groups with the material chosen in the side panel.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Parts;
use crate::material;
use crate::render::Item;
use eframe::egui::{Color32, Key, Modifiers, Painter, vec2};
use std::collections::HashSet;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Boya",
    en: "Paint",
    key: Some(Key::B),
    icon: |i| {
        i.fill(&[(5., 10.), (13., 4.), (19., 12.), (11., 18.)]);
        i.dot(19.5, 17.5, 2.6);
    },
    make: || Box::new(Paint),
};

struct Paint;

/// How far a click spreads.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    One,
    /// Neighbours of the same colour, and theirs.
    Connected,
    /// Everything of the same colour.
    Same,
    /// The same colour on the same connected object.
    Object,
    Sample,
}

impl Fill {
    fn of(m: Modifiers) -> Self {
        match (m.command, m.shift, m.alt) {
            (_, _, true) => Self::Sample,
            (true, true, _) => Self::Object,
            (true, false, _) => Self::Connected,
            (false, true, _) => Self::Same,
            _ => Self::One,
        }
    }
}

/// Faces and groups a click would paint.
fn targets(app: &App, hit: Item, fill: Fill) -> HashSet<Item> {
    let (m, insts) = (&app.doc.model, &app.doc.insts);
    // Colours are compared on the side of the surface that is in view.
    let back = matches!(hit, Item::Face(f) if app.sees_back(f));
    let colour = match hit {
        Item::Face(f) => m.face(f).and_then(|f| f.color.on(back)),
        Item::Inst(i) => insts.get(i as usize).and_then(|i| i.color),
        _ => return HashSet::new(),
    };
    let colour = colour.map(material::Paint::bare);
    let same = |i: &Item| match *i {
        Item::Face(f) => m.face(f).is_some_and(|f| f.color.on(back).map(material::Paint::bare) == colour && app.sees_face(f)),
        Item::Inst(i) => insts.get(i as usize).is_some_and(|x| x.color.map(material::Paint::bare) == colour && app.sees_inst(x)),
        _ => false,
    };
    let mut items: HashSet<Item> = match (fill, hit) {
        // A selected face stands for the whole selection.
        (Fill::One, _) if app.sel.contains(&hit) => app.sel.clone(),
        (Fill::One, _) | (_, Item::Inst(_)) if fill != Fill::Same => app.unit(hit),
        (Fill::Connected, Item::Face(f)) => m.same_colour_around(f, back).into_iter().map(Item::Face).collect(),
        (Fill::Object, _) => app.connected(&HashSet::from([hit])).into_iter().filter(same).collect(),
        _ => {
            let insts = (0..insts.len() as u32).map(Item::Inst);
            m.faces().map(|x| Item::Face(x.0)).chain(insts).filter(same).collect()
        }
    };
    items.retain(|i| matches!(i, Item::Face(_) | Item::Inst(_)));
    items
}

impl Tool for Paint {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Yüzeyin gördüğün tarafını ya da grubu tıkla · Alt: renk al · Ctrl: bağlı aynı renkler · Shift: aynı renklerin hepsi · Ctrl+Shift: aynı nesnede",
            "Click the side of a face you see, or a group · Alt: sample · Ctrl: connected same colour · Shift: all same colour · Ctrl+Shift: on the same object",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let Some(hit) = app.surface_at(e.pos) else { return };
        let fill = Fill::of(e.mods);
        if fill == Fill::Sample {
            let colour = match hit {
                Item::Face(f) => app.doc.model.face(f).and_then(|x| x.color.on(app.sees_back(f))).or(app.doc.look().color),
                Item::Inst(i) => app.doc.insts.get(i as usize).and_then(|i| i.color),
                _ => return,
            };
            app.take_paint(colour);
            // Painting on from here continues the picture.
            app.source = if let Item::Face(f) = hit { app.doc.model.uv_of(f, app.sees_back(f)).map(|uv| (f, uv)) } else { None };
            return;
        }
        let p = Parts::of(&targets(app, hit, fill));
        if p.faces.is_empty() && p.insts.is_empty() {
            return;
        }
        let (c, from) = (app.color, app.source);
        let sides = match hit {
            Item::Face(f) if fill == Fill::One => app.doc.model.facing(&p.faces, f, app.sees_back(f)),
            Item::Face(f) => p.faces.iter().map(|g| (*g, app.sees_back(f))).collect(),
            _ => p.faces.iter().map(|g| (*g, false)).collect(),
        };
        app.edit_doc(|d| {
            d.paint_sides(&sides, c, from);
            c.into_iter().for_each(|c| d.bring(c));
            d.paint_insts(&p.insts, c);
        });
        // Face by face the picture goes on round a corner or a curve.
        if from.is_some() && let Item::Face(f) = hit {
            app.source = app.doc.model.uv_of(f, app.sees_back(f)).map(|uv| (f, uv));
        }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let fill = Fill::of(e.mods);
        let hit = app.surface_at(e.pos);
        if fill != Fill::Sample
            && let Some(hit) = hit
        {
            let [r, g, b] = app.color.and_then(|c| app.rgb(c)).unwrap_or([245, 245, 240]);
            app.tint_all(p, &targets(app, hit, fill), Color32::from_rgba_unmultiplied(r, g, b, 170));
        }
        let text = match fill {
            Fill::One => return,
            Fill::Connected => app.t("Bağlı aynı renkler", "Connected same colour"),
            Fill::Same => app.t("Aynı renklerin hepsi", "All of the same colour"),
            Fill::Object => app.t("Aynı nesnede aynı renk", "Same colour on this object"),
            Fill::Sample => app.t("Renk al", "Sample colour"),
        };
        app.label(p, e.pos + vec2(14.0, 10.0), text);
    }
}
