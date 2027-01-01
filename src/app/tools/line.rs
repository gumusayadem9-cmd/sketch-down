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
    editing: bool,
    /// The segment drawn last, for retyping its length.
    last: Option<(DVec3, DVec3)>,
}

impl Line {
    fn finish(&mut self, app: &mut App, a: DVec3, b: DVec3) -> bool {
        if app.dist(a, b) < 1e-4 {
            return false;
        }
        self.editing = false;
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
        Self::endpoint(app, from, towards, text).is_some_and(|to| self.finish(app, from, to))
    }

    fn endpoint(app: &App, from: DVec3, towards: DVec3, text: &str) -> Option<DVec3> {
        let to = app.coordinates(text, from).or_else(|| {
            let length = app.unit.parse(text)?;
            Some(from + app.frame().along(towards - from, length)?)
        })?;
        (to.is_finite() && app.dist(from, to) >= 1e-4).then_some(to)
    }

    fn target(&self, app: &App, e: &Pointer) -> Option<(DVec3, DVec3, bool)> {
        if app.retypable && let Some((a,b)) = self.last
            && (self.editing || (!app.typed.is_empty() && (self.from.is_none() || app.dist(b,e.snap.p) < 1e-4))) {
            return Some((a,b,true));
        }
        Some((self.from?, e.snap.p, false))
    }
}

impl Tool for Line {
    fn edit_last_line(&mut self) {
        self.editing = self.last.is_some();
    }
    fn hint(&self) -> (&'static str, &'static str) {
        if self.editing {
            ("Yeni uzunluğu yaz ve Enter’a bas · Esc: iptal", "Type a new length and press Enter · Esc: cancel")
        } else if self.from.is_none() {
            ("Başlangıç noktasını tıkla · Ok tuşları: eksene kilitle", "Click the start point · Arrows: lock axis")
        } else {
            (
                "Yön ver, uzunluk yaz ve Enter’a bas (120 cm) · Oklar: eksen · Shift: yönü tut · Esc: bitir",
                "Point, type a length (120 cm) and press Enter · Arrows: axis · Shift: hold direction · Esc: finish",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.editing = false;
        match self.from {
            Some(from) => {
                self.finish(app, from, e.snap.p);
            }
            None => self.from = Some(e.snap.p),
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if self.editing { return false; }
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
        self.editing = false;
        self.from = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Uzunluk", "Length")
    }
    fn busy(&self) -> bool {
        self.editing || self.from.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.from, axes: true, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        use eframe::egui::{Color32, Stroke, vec2};
        let Some((a, toward, previous)) = self.target(app,e) else {
            app.mark_snap(p,e);
            return;
        };
        let typed = Self::endpoint(app,a,toward,&app.typed);
        let b = typed.unwrap_or(toward);
        if typed.is_some() || previous {
            let blue = Color32::from_rgb(10, 107, 225);
            app.seg(p,a,b,Stroke::new(3.0, blue));
            if let Some(pos) = app.project(b) { p.circle_filled(pos,4.0,blue); }
        } else {
            app.mark_snap(p,e);
            app.seg(p,a,b,Stroke::new(if e.snap.via.locked {3.8} else {2.2}, e.snap.line_color()));
        }
        let text = app.unit.fmt(app.dist(a,b));
        app.reading.replace(text.clone());
        let f = app.frame();
        if let Some([u,v]) = app.camera.project_seg(f.world(a),f.world(b),app.rect)
            .and_then(|[u,v]| crate::app::snap::clip(app.rect,u,v)) {
            let mid = u.lerp(v,0.5);
            let at = mid - vec2(26., 28.);
            let bounds = app.rect.shrink(8.);
            app.label(p, bounds.clamp(at.min(bounds.max - vec2(92.,20.))), &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_matches_committed_length() {
        let mut app = App::headless();
        app.keys_typed("l");
        app.click(DVec3::ZERO);
        let e = app.at(DVec3::X);
        app.keys_typed("125,5cm");
        let preview = Line::endpoint(&app, DVec3::ZERO, e.snap.p, &app.typed).unwrap();
        assert!(preview.distance(DVec3::X * 1.255) < 1e-6);
        assert!(app.undo.is_empty());
        app.enter(&e);
        assert_eq!(app.tool().snapping().anchor, Some(preview));
    }
}
