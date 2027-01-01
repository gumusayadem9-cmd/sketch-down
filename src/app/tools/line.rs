//! Chained lines; closing a planar loop makes a face.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::infer::Lines;
use crate::app::snap::Snapping;
use eframe::egui::{Key, Painter};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Çizgi",
    en: "Line",
    key: Some(Key::L),
    icon: |i| {
        i.line(&[(5., 19.), (19., 5.)]);
        i.dot(5., 19., 2.2);
        i.dot(19., 5., 2.2);
    },
    make: || Box::new(Line::default()),
};

#[derive(Default)]
struct Line {
    from: Option<DVec3>,
    /// The segment drawn last, for retyping its length.
    last: Option<(DVec3, DVec3)>,
}

impl Line {
    fn finish(&mut self, app: &mut App, a: DVec3, b: DVec3) -> bool {
        if app.dist(a, b) < 1e-4 {
            return false;
        }
        let before = app.doc.model.faces().count();
        app.edit(|m| m.draw(&[(a, b)], false));
        app.lock = None;
        // Closing a face ends the chain, as in SketchUp.
        let closed = app.doc.model.faces().count() != before;
        self.from = (!closed).then_some(b);
        self.last = Some((a, b));
        app.offer_retype();
        true
    }
    fn finish_typed(&mut self, app: &mut App, from: DVec3, towards: DVec3, text: &str) -> bool {
        if let Some(to) = app.coordinates(text, from) {
            return self.finish(app, from, to);
        }
        let len = app.unit.parse(text);
        let Some(d) = len.and_then(|l| app.frame().along(towards - from, l)) else { return false };
        self.finish(app, from, from + d)
    }
}

impl Tool for Line {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.from.is_none() {
            ("Başlangıç noktasını tıkla · Ok tuşları: eksene kilitle", "Click the start point · Arrows: lock axis")
        } else {
            (
                "Bitişi tıkla ya da yaz: uzunluk, [x;y;z], <x;y;z> · Oklar: eksen, aşağı ok: paralel/dik · Shift: yönü tut · Alt: çıkarım · Esc: bitir",
                "Click the end or type a length, [x,y,z], <x,y,z> · Arrows: axis, down arrow: parallel/square · Shift: hold direction · Alt: inference · Esc: finish",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.from {
            Some(from) => {
                self.finish(app, from, e.snap.p);
            }
            None => self.from = Some(e.snap.p),
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        let Some(from) = self.from else { return false };
        // While the pointer has not left the end of the last segment, that is what is meant.
        let just_drawn = app.retypable && self.last.is_some_and(|l| l.1 == from);
        if just_drawn && app.dist(from, e.snap.p) < 1e-4 {
            return false;
        }
        self.finish_typed(app, from, e.snap.p, text)
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        self.last.is_some_and(|(a, b)| self.finish_typed(app, a, b, text))
    }
    fn alt(&mut self, app: &mut App) {
        app.infer.lines = match app.infer.lines {
            Lines::All => Lines::None,
            Lines::None => Lines::Relations,
            Lines::Relations => Lines::All,
        };
    }
    fn cancel(&mut self, _: &mut App) {
        self.from = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Uzunluk", "Length")
    }
    fn busy(&self) -> bool {
        self.from.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.from, axes: true, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(from) = self.from {
            app.rubber_band(p, from, e);
        }
        app.mark_snap(p, e);
    }
}
