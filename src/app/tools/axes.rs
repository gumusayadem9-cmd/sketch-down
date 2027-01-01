//! Axes: putting the drawing axes elsewhere. Drawing, inference and typed coordinates follow them.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::commands::{Command, command};
use crate::app::snap::{AXES, AXIS_COLORS, Snapping};
use crate::render::Item;
use eframe::egui::{Painter, Stroke};
use glam::{DAffine3, DMat3, DVec3};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Eksenler",
    en: "Axes",
    key: None,
    icon: |i| {
        i.line(&[(8., 16.), (8., 3.)]);
        i.line(&[(8., 16.), (21., 16.)]);
        i.accent(&[(8., 16.), (2., 22.)]);
        i.dot(8., 16., 2.0);
    },
    make: || Box::new(Axes::default()),
};

command!(RESET, "Eksenleri sıfırla", "Reset the axes", &[], |a| a.doc.depth() == 0 && a.doc.root() != DAffine3::IDENTITY, |a, _| {
    let back = a.doc.root().inverse();
    a.place_axes(&back);
});
command!(ALIGN, "Eksenleri buna hizala", "Align the axes to this", &[], |a| sole_face(a).is_some(), |a, _| {
    if let Some(xf) = sole_face(a).and_then(|f| along_face(a, f)) {
        a.place_axes(&xf);
    }
});

fn sole_face(app: &App) -> Option<u32> {
    let mut s = app.sel.iter();
    if let (Some(Item::Face(f)), None) = (s.next(), s.next()) { Some(*f) } else { None }
}
/// Blue along the normal, red along the longest edge, from where that begins.
fn along_face(app: &App, face: u32) -> Option<DAffine3> {
    let m = &app.doc.model;
    let (f, l) = (m.face(face)?, &m.face(face)?.loops[0]);
    let side = |i: usize| (m.v(l[i]), m.v(l[(i + 1) % l.len()]));
    let longest = (0..l.len()).map(side).reduce(|a, b| if b.0.distance(b.1) > a.0.distance(a.1) + 1e-9 { b } else { a })?;
    frame(longest.0, longest.1, longest.0 + f.n.cross(longest.1 - longest.0))
}
/// Axes at `o` with red towards `x`, and green on the side of `y`.
fn frame(o: DVec3, x: DVec3, y: DVec3) -> Option<DAffine3> {
    let u = (x - o).try_normalize()?;
    let n = u.cross(y - o).try_normalize()?;
    Some(DAffine3 { matrix3: DMat3::from_cols(u, n.cross(u), n), translation: o })
}

#[derive(Default)]
struct Axes {
    origin: Option<DVec3>,
    x: Option<DVec3>,
}

impl Axes {
    /// The axes as they would be with a click here, and how many of them are settled.
    fn shown(&self, e: &Pointer) -> DAffine3 {
        let p = e.snap.p;
        let Some(o) = self.origin else { return DAffine3::from_translation(p) };
        let plain = DAffine3::from_translation(o);
        match self.x {
            Some(x) => frame(o, x, p).unwrap_or(plain),
            // Green stays level where that is possible.
            None => {
                let up = if (p - o).cross(DVec3::Z).length() < 1e-9 { DVec3::Y } else { DVec3::Z.cross(p - o) };
                frame(o, p, o + up).unwrap_or(plain)
            }
        }
    }
}

impl App {
    /// Gives the group being edited these axes, in its present coordinates, as one step.
    fn place_axes(&mut self, xf: &DAffine3) {
        self.cancel();
        self.edit_doc(|d| d.set_axes(xf));
        self.axes = true;
    }
}

impl Tool for Axes {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.origin, self.x) {
            (None, _) => ("Yeni başlangıç noktasını tıkla · Çift tıkla: yalnızca taşı", "Click the new origin · Double-click: only move"),
            (_, None) => ("Kırmızı eksenin yönünü tıkla", "Click the direction of the red axis"),
            _ => ("Yeşil eksenin tarafını tıkla", "Click the side of the green axis"),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let p = e.snap.p;
        match (self.origin, self.x) {
            (None, _) => self.origin = Some(p),
            (Some(o), None) if app.dist(o, p) > 1e-5 => self.x = Some(p),
            (Some(o), Some(x)) => {
                if let Some(xf) = frame(o, x, p) {
                    *self = Self::default();
                    app.place_axes(&xf);
                }
            }
            _ => {}
        }
        app.lock = None;
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.clicks == 2 && !e.dragged && let (Some(o), None) = (self.origin, self.x) {
            *self = Self::default();
            app.place_axes(&DAffine3::from_translation(o));
        } else if e.dragged && self.busy() {
            self.press(app, e);
        }
    }
    fn cancel(&mut self, _: &mut App) {
        *self = Self::default();
    }
    fn busy(&self) -> bool {
        self.origin.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.origin, axes: true, on_axes: self.origin.is_none(), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let xf = self.shown(e);
        let o = xf.translation;
        let w = app.frame().world(o);
        let reach = app.camera.span(w, app.rect, 70.0);
        for (a, c) in AXES.into_iter().zip(AXIS_COLORS) {
            if let Some(d) = app.frame().along(xf.transform_vector3(a), reach) {
                app.seg(p, o, o + d, Stroke::new(2.4, c));
            }
        }
        app.mark_snap(p, e);
    }
}
