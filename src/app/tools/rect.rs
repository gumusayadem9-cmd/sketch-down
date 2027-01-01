//! Rectangles by two corners or typed sides.

use super::shape::{NEAR, Outline, Start, finish, near, on_point, outline};
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Snapping;
use crate::geom::Basis;
use eframe::egui::{Color32, Key, Painter, Shape, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Dikdörtgen",
    en: "Rectangle",
    key: Some(Key::R),
    icon: |i| {
        i.fill(&[(4., 7.), (20., 7.), (20., 17.), (4., 17.)]);
        i.dot(4., 17., 2.2);
        i.dot(20., 7., 2.2);
    },
    make: || Box::new(Rect::default()),
};

const GOLDEN: f64 = 1.618_033_988_749_895;

#[derive(Default)]
struct Rect {
    start: Option<Start>,
    /// The first click is the middle instead of a corner.
    centred: bool,
    /// Height to width of a square or golden rectangle, while the pointer is at one.
    ratio: Option<f64>,
    last: Option<Drawn>,
}

/// The rectangle drawn last.
#[derive(Clone, Copy)]
struct Drawn {
    /// Its first corner, or its middle.
    from: DVec3,
    sides: [DVec3; 2],
    centred: bool,
}

impl Drawn {
    fn corners(&self) -> [DVec3; 4] {
        let [u, v] = self.sides;
        let o = if self.centred { self.from - (u + v) * 0.5 } else { self.from };
        [o, o + u, o + u + v, o + v]
    }
    /// Gives the sides the typed lengths, keeping their directions; `3;` and `;4` change only one.
    fn typed(self, app: &App, text: &str) -> Option<Self> {
        let (f, [u, v]) = (app.frame(), self.sides);
        let one = |s: &str| app.unit.parse(s);
        let sides = if let Some((w, h)) = app.unit.parse_pair(text) {
            [f.along(u, w)?, f.along(v, h)?]
        } else if let Some(w) = text.trim().strip_suffix([';', ',', 'x']).and_then(one) {
            [f.along(u, w)?, v]
        } else {
            [u, f.along(v, text.trim().strip_prefix([';', ',', 'x']).and_then(one)?)?]
        };
        Some(Self { sides, ..self })
    }
}

impl Rect {
    fn finish(&mut self, app: &mut App, d: Drawn) -> bool {
        let done = finish(app, &d.corners(), Outline::Lines);
        if done {
            self.last = Some(d);
        }
        done
    }
    /// The rectangle towards the pointer, and its proportion when that is a special one.
    fn drawn(&self, app: &App, s: &Start, e: &Pointer) -> (Drawn, Option<f64>) {
        let n = s.normal_to(app, e);
        let (b, d) = (Basis::new(s.from, n), s.to(app, e, n) - s.from);
        let d = if self.centred { d * 2.0 } else { d };
        let round = |v: DVec3| {
            let f = app.frame();
            if on_point(e) { v } else { f.along(v, app.unit.round(f.len(v))).unwrap_or(v) }
        };
        let sides = [b.u * d.dot(b.u), b.v * d.dot(b.v)].map(round);
        let now = Drawn { from: s.from, sides, centred: self.centred };
        let [w, h] = sides.map(|v| app.frame().len(v));
        if w < 1e-9 || h < 1e-9 {
            return (now, None);
        }
        // The nearest rectangle of a given proportion.
        let shaped = |k: f64| {
            let t = (w + h * k) / (1.0 + k * k);
            Drawn { sides: [sides[0] * (t / w), sides[1] * (t * k / h)], ..now }
        };
        if let (true, Some(k)) = (e.mods.shift, self.ratio) {
            return (shaped(k), Some(k));
        }
        if on_point(e) {
            return (now, None);
        }
        let found = [1.0, GOLDEN, 1.0 / GOLDEN].into_iter().find(|&k| near(app, shaped(k).corners()[2], e, NEAR));
        (found.map_or(now, shaped), found)
    }
}

impl Tool for Rect {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.start.is_some(), self.centred) {
            (false, false) => ("İlk köşeyi tıkla · Ctrl: merkezden çiz", "Click the first corner · Ctrl: from the centre"),
            (false, true) => ("Merkezi tıkla · Ctrl: köşeden çiz", "Click the centre · Ctrl: from a corner"),
            _ => (
                "Karşı köşeyi tıkla ya da 3;4 yaz + Enter · Shift: oranı koru · Ctrl: merkezden · Ok tuşları: düzlem",
                "Click the opposite corner or type 3;4 + Enter · Shift: keep proportion · Ctrl: from centre · Arrows: plane",
            ),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match self.start.take() {
            Some(s) => {
                let d = self.drawn(app, &s, e).0;
                self.finish(app, d);
            }
            None => self.start = Some(Start::new(app, e)),
        }
        self.ratio = None;
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let Some(s) = self.start {
            self.ratio = self.drawn(app, &s, e).1;
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        let Some(s) = self.start else { return false };
        // Towards the pointer, or the positive side when it says nothing.
        let (mut d, _) = self.drawn(app, &s, e);
        let b = Basis::new(s.from, s.normal_to(app, e));
        for (side, axis) in d.sides.iter_mut().zip([b.u, b.v]) {
            if side.length() < 1e-9 {
                *side = axis * 1e-9;
            }
        }
        let done = d.typed(app, text).is_some_and(|d| self.finish(app, d));
        if done {
            self.start = None;
        }
        done
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        self.last.and_then(|d| d.typed(app, text)).is_some_and(|d| self.finish(app, d))
    }
    fn chosen(&mut self, _: &mut App) {
        self.centred = false;
    }
    fn ctrl(&mut self, _: &mut App) {
        self.centred = !self.centred;
    }
    fn cancel(&mut self, _: &mut App) {
        self.start = None;
        self.ratio = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Boyutlar", "Dimensions")
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(s) = self.start {
            let (d, ratio) = self.drawn(app, &s, e);
            let c = d.corners();
            outline(app, p, &c);
            let (f, [u, v]) = (app.frame(), d.sides);
            let mut text = format!("{} × {}", app.unit.fmt(f.len(u)), app.unit.fmt(f.len(v)));
            if let Some(k) = ratio {
                text += if k == 1.0 { app.t(" · Kare", " · Square") } else { app.t(" · Altın oran", " · Golden section") };
                if let (Some(a), Some(b)) = (app.project(c[0]), app.project(c[2])) {
                    let blue = Color32::from_rgb(40, 110, 230);
                    p.extend(Shape::dashed_line(&[a, b], Stroke::new(1.5, blue), 2.0, 5.0));
                }
            }
            app.measured(p, e, &text);
        }
        app.mark_snap(p, e);
    }
}
