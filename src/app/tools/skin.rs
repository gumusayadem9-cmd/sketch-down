//! Places the picture on a face with three pins: one moves it, one turns and sizes it,
//! one stretches it upward and sideways.

use super::{Pointer, Tool, ToolInfo};
use crate::app::{App, commands};
use crate::doc::Doc;
use crate::geom::Plane;
use crate::material::Uv;
use crate::render::Item;
use commands::{Command, Entry, Menu};
use eframe::egui::{Color32, CursorIcon, Painter, Pos2, Stroke};
use glam::{DQuat, DVec2, DVec3};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Doku konumu",
    en: "Texture position",
    key: None,
    icon: |i| {
        i.line(&[(3., 4.), (21., 4.), (21., 20.), (3., 20.), (3., 4.)]);
        i.line(&[(3., 12.), (21., 12.)]);
        i.line(&[(9., 4.), (9., 12.)]);
        i.line(&[(15., 12.), (15., 20.)]);
        i.dot(3., 20., 2.4);
        i.dot(21., 20., 2.4);
    },
    make: || Box::new(Skin::default()),
};

commands::command!(PLACE, "Konumlandır", "Position", &[], papered, |a, _| a.set_tool(&INFO));
commands::command!(TURN, "90° döndür", "Turn by 90°", &[], papered, |a, _| a.lay_picture(|uv, _| Uv { u: uv.v.map(|x| -x), v: uv.u, ..uv }));
commands::command!(RESET, "Sıfırla", "Reset", &[], papered, |a, _| a.lay_picture(|_, n| Uv::aligned(n)));
static PROJECT: Command = Command {
    tr: "Yansıt",
    en: "Projected",
    keys: &[],
    enabled: papered,
    on: Some(|a| a.papered().is_some_and(|(_, uv)| uv.projected)),
    run: |a, _| a.lay_picture(|uv, _| Uv { projected: !uv.projected, ..uv }),
};
/// For the context menu.
pub static MENU: Menu =
    Menu { tr: "Doku", en: "Texture", entries: &[Entry::Cmd(&PLACE), Entry::Cmd(&TURN), Entry::Cmd(&RESET), Entry::Cmd(&PROJECT)] };

fn papered(a: &App) -> bool {
    a.papered().is_some()
}

const PINS: [Color32; 3] = [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 150, 70), Color32::from_rgb(40, 90, 220)];
const REACH: f32 = 11.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    /// The picture itself; where it was taken.
    Body(DVec3),
    Pin(usize),
}

struct Drag {
    hold: Hold,
    base: Doc,
    /// World positions of the pins when it began.
    from: [DVec3; 3],
}

#[derive(Default)]
struct Skin {
    face: Option<u32>,
    /// The copy of the picture whose corners are pinned.
    cell: DVec2,
    drag: Option<Drag>,
}

impl Skin {
    fn take(&mut self, app: &App, f: u32) -> bool {
        let Some((uv, size)) = spread(app, f) else { return false };
        let m = &app.doc.model;
        let l = &m.face(f).unwrap().loops[0];
        let mid = l.iter().map(|&v| m.v(v)).sum::<DVec3>() / l.len() as f64;
        self.cell = (uv.at(mid) / size - 0.5).round();
        self.face = Some(f);
        true
    }
    /// The face still shows a picture.
    fn live(&self, app: &App) -> Option<u32> {
        self.face.filter(|&f| spread(app, f).is_some())
    }
    fn places(&self, size: DVec2) -> [DVec2; 3] {
        [self.cell, self.cell + DVec2::X, self.cell + DVec2::Y].map(|c| c * size)
    }
    /// The pins in active coordinates.
    fn pins(&self, app: &App) -> Option<[DVec3; 3]> {
        let f = self.live(app)?;
        let (uv, size) = spread(app, f)?;
        let pl = app.doc.model.plane(app.doc.model.face(f)?);
        let [a, b, c] = self.places(size).map(|p| uv.point(p, &pl));
        Some([a?, b?, c?])
    }
    fn pin_at(&self, app: &App, pos: Pos2) -> Option<usize> {
        let pins = self.pins(app)?;
        let gap = |i: &usize| app.project(pins[*i]).map_or(f32::MAX, |q| q.distance(pos));
        (0..3).min_by(|a, b| gap(a).total_cmp(&gap(b))).filter(|i| gap(i) < REACH)
    }
    fn lay(&self, app: &mut App, world: [DVec3; 3]) -> bool {
        let Some(f) = self.live(app) else { return false };
        let fr = app.frame();
        let (Some((old, size)), Some(c)) = (spread(app, f), app.doc.model.face(f).and_then(|x| x.color.on(app.sees_back(f)))) else { return false };
        let Some(uv) = Uv::through(world.map(|p| fr.local(p)), self.places(size)) else { return false };
        let back = app.sees_back(f);
        app.doc.model.paint_side(f, back, Some(c.placed(Uv { projected: old.projected, ..uv })));
        app.touch_model();
        true
    }
    fn plane(&self, app: &App) -> Option<Plane> {
        Some(app.doc.model.plane(app.doc.model.face(self.live(app)?)?))
    }
}

/// How the picture on the side of a face in view lies, and its size.
fn spread(app: &App, f: u32) -> Option<(Uv, DVec2)> {
    let back = app.sees_back(f);
    let id = app.doc.model.face(f)?.color.on(back)?.id()?;
    Some((app.doc.model.uv_of(f, back)?, app.doc.materials.get(id)?.texture.as_ref()?.size.into()))
}

/// `from` with one pin moved to `to`. The others keep the picture square unless it is the last.
fn pulled(from: [DVec3; 3], pin: usize, to: DVec3, n: DVec3, keep_size: bool) -> [DVec3; 3] {
    let [o, a, b] = from;
    match pin {
        0 => from.map(|p| p + to - o),
        1 => {
            let (old, new) = (a - o, to - o);
            let size = if keep_size { 1.0 } else { new.length() / old.length() };
            if !(size > 1e-4) || new.length() < 1e-9 {
                return from;
            }
            let angle = old.cross(new).dot(n).atan2(old.dot(new));
            let q = DQuat::from_axis_angle(n, angle);
            [o, o + q * old * size, o + q * (b - o) * size]
        }
        _ => [o, a, to],
    }
}

impl Tool for Skin {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.face.is_none() {
            return ("Resimli bir yüzeyi tıkla", "Click a face that shows a picture");
        }
        (
            "Sürükle ya da kırmızı iğne: taşı · Yeşil: döndür ve boyutlandır (Shift: yalnız döndür) · Mavi: esnet · Açı yaz: döndür · Dışına tıkla: bitir",
            "Drag or red pin: move · Green: turn and size (Shift: turn only) · Blue: stretch · Type an angle: turn · Click outside: done",
        )
    }
    fn chosen(&mut self, app: &mut App) {
        self.face = None;
        if let Some((f, _)) = app.papered() {
            self.take(app, f);
            // The marks of a selection would cover the picture.
            app.select_none();
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let under = app.surface_at(e.pos);
        let hold = match (self.pin_at(app, e.pos), under) {
            (Some(i), _) => Hold::Pin(i),
            (None, Some(Item::Face(f))) if self.live(app) == Some(f) => {
                let Some(p) = self.plane(app).and_then(|pl| app.on_plane(e.pos, &pl)) else { return };
                Hold::Body(app.frame().world(p))
            }
            (None, Some(Item::Face(f))) => {
                self.face = None;
                self.take(app, f);
                return;
            }
            _ => {
                self.face = None;
                return;
            }
        };
        let Some(pins) = self.pins(app) else { return };
        let fr = app.frame();
        self.drag = Some(Drag { hold, base: app.doc.clone(), from: pins.map(|p| fr.world(p)) });
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let (Some(d), Some(pl)) = (&self.drag, self.plane(app)) else { return };
        let (from, fr) = (d.from, app.frame());
        let n = fr.normal(pl.n);
        let to = match d.hold {
            Hold::Body(at) => app.on_plane(e.pos, &pl).map(|p| pulled(from, 0, from[0] + fr.world(p) - at, n, false)),
            Hold::Pin(i) => app.onto(e, &pl).map(|p| pulled(from, i, fr.world(p), n, e.mods.shift)),
        };
        if let Some(to) = to {
            self.lay(app, to);
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if !e.dragged {
            self.cancel_drag(app);
        } else if let Some(d) = self.drag.take() {
            app.commit(d.base);
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let angle = text.trim().trim_end_matches('°').replace(',', ".").parse::<f64>();
        let (Ok(angle), Some(pins), Some(pl), None) = (angle, self.pins(app), self.plane(app), &self.drag) else { return false };
        let (fr, base) = (app.frame(), app.doc.clone());
        let q = DQuat::from_axis_angle(fr.normal(pl.n), angle.to_radians());
        let [o, a, b] = pins.map(|p| fr.world(p));
        let done = angle.is_finite() && self.lay(app, [o, o + q * (a - o), o + q * (b - o)]);
        if done {
            app.commit(base);
        }
        done
    }
    fn cancel(&mut self, app: &mut App) {
        // Esc gives up a movement first, and then the face.
        if self.drag.is_some() { self.cancel_drag(app) } else { self.face = None }
    }
    fn busy(&self) -> bool {
        self.drag.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if self.face.is_none()
            && let Some(Item::Face(f)) = app.surface_at(e.pos)
            && spread(app, f).is_some()
        {
            app.tint_item(p, Item::Face(f));
        }
    }
    fn annotate(&self, app: &App, p: &Painter) {
        let Some([o, a, b]) = self.pins(app) else { return };
        let c = a + b - o;
        let s = Stroke::new(1.5, Color32::from_rgb(40, 110, 230));
        for (x, y) in [(o, a), (a, c), (c, b), (b, o)] {
            app.seg(p, x, y, s);
        }
        for (q, c) in [o, a, b].into_iter().zip(PINS) {
            if let Some(q) = app.project(q) {
                p.circle(q, 6.0, c, Stroke::new(1.5, Color32::WHITE));
            }
        }
    }
    fn cursor(&self) -> CursorIcon {
        match (&self.drag, self.face) {
            (Some(_), _) => CursorIcon::Grabbing,
            (_, Some(_)) => CursorIcon::Grab,
            _ => CursorIcon::Crosshair,
        }
    }
}

impl Skin {
    fn cancel_drag(&mut self, app: &mut App) {
        if let Some(d) = self.drag.take() {
            app.restore(d.base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{cube, near};
    use crate::material::Paint;
    use glam::dvec3;

    #[test]
    fn pins_place_the_picture() {
        let mut app = cube();
        app.choose_paint(Some(Paint::of(1)));
        let top = dvec3(0.9, 1.2, 2.0);
        app.click(top);
        app.select_none();
        app.set_tool(&INFO);
        app.click(top);
        let at = |app: &App, p: DVec3| {
            let (uv, size) = spread(app, app.doc.model.faces().find(|f| f.1.color.front.is_some()).unwrap().0).unwrap();
            uv.at(p) / size
        };
        near(at(&app, top).x, 0.9);
        // Turned by typing, about the red pin.
        app.measure("90", top);
        let f = app.doc.model.faces().find(|f| f.1.color.front.is_some()).unwrap().0;
        let uv = app.doc.model.uv_of(f, false).unwrap();
        assert!((uv.u[0].abs() < 1e-9) && (uv.u[1].abs() - 1.0).abs() < 1e-9, "{uv:?}");
        let steps = app.undo.len();
        // The picture follows the pointer, in one undo step.
        let (from, to) = (dvec3(0.5, 0.52, 2.0), dvec3(1.3, 0.9, 2.0));
        let held = at(&app, from);
        app.hover(from);
        let e = app.at(from);
        app.pointer_down(&e);
        app.hover(dvec3(0.8, 0.8, 2.0));
        app.hover(to);
        let mut e = app.at(to);
        e.dragged = true;
        app.with_tool(|t, app| t.release(app, &e));
        assert!(at(&app, to).distance(held) < 1e-3, "{} {held}", at(&app, to));
        assert_eq!(app.undo.len(), steps + 1);
        app.select_paint(Paint::of(1));
        app.lay_picture(|_, n| Uv::aligned(n));
        assert_eq!(app.papered().unwrap().1, Uv::aligned(DVec3::Z));
        app.step(true);
        assert!(app.doc.model.volume().is_some());
    }

    #[test]
    fn the_green_pin_turns_and_sizes() {
        let from = [dvec3(1., 1., 0.), dvec3(2., 1., 0.), dvec3(1., 3., 0.)];
        let [o, a, b] = pulled(from, 1, dvec3(1., 3., 0.), DVec3::Z, false);
        assert!(o == from[0] && a.distance(dvec3(1., 3., 0.)) < 1e-12 && b.distance(dvec3(-3., 1., 0.)) < 1e-12);
        let [_, a, _] = pulled(from, 1, dvec3(1., 3., 0.), DVec3::Z, true);
        assert!(a.distance(dvec3(1., 2., 0.)) < 1e-12);
        assert_eq!(pulled(from, 1, from[0], DVec3::Z, false), from);
        assert_eq!(pulled(from, 2, from[0], DVec3::Z, false)[1], from[1]);
    }
}
