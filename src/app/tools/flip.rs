//! Mirroring at planes through the selection's box, or at any face.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::cage::Cage;
use crate::app::grab::Grab;
use crate::app::selection::Pick;
use crate::app::snap::{AXES, AXIS_COLORS, Snapping};
use crate::frame::Frame;
use crate::render::Item;
use eframe::egui::{Color32, Mesh, Painter, Stroke};
use glam::{DAffine3, DMat3, DVec3};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Aynala",
    en: "Flip",
    key: None,
    icon: |i| {
        i.fill(&[(9., 5.), (9., 19.), (2., 19.)]);
        i.line(&[(15., 5.), (22., 19.), (15., 19.), (15., 5.)]);
        i.accent(&[(12., 2.5), (12., 6.5)]);
        i.accent(&[(12., 9.5), (12., 14.)]);
        i.accent(&[(12., 17.), (12., 21.5)]);
    },
    make: || Box::new(Flip::default()),
};

const FACE_COLOR: Color32 = Color32::from_rgb(210, 40, 190);

/// A plane to mirror at, as its four corners in active coordinates.
#[derive(Clone, Copy)]
struct Mirror {
    at: At,
    corners: [DVec3; 4],
    color: Color32,
}

#[derive(Clone, Copy)]
enum At {
    /// Across this axis of the box, through its centre.
    Axis(usize, Cage),
    /// The plane of a face: a point of it and its unit normal, in the world.
    Face(DVec3, DVec3),
}

impl Mirror {
    /// How the plane moves when it is dragged one unit, in active coordinates.
    fn way(&self, f: &Frame) -> DVec3 {
        match self.at {
            At::Axis(i, c) => c.xf.matrix3.col(i),
            At::Face(o, n) => f.local(o + n) - f.local(o),
        }
    }
    /// The reflection after moving the plane by `d` times `way`.
    fn xf(&self, app: &App, d: f64) -> DAffine3 {
        match self.at {
            At::Axis(i, c) => {
                let o = DAffine3::from_translation(c.inner(DVec3::ZERO) + AXES[i] * d);
                c.apply(o * DAffine3::from_scale(DVec3::ONE - 2.0 * AXES[i]) * o.inverse())
            }
            At::Face(o, n) => {
                let (w, o) = (app.doc.xf(), DAffine3::from_translation(o + n * d));
                let outer = DMat3::from_cols(n * n.x, n * n.y, n * n.z);
                w.inverse() * o * DAffine3::from_mat3(DMat3::IDENTITY - 2.0 * outer) * o.inverse() * w
            }
        }
    }
}

struct Drag {
    mirror: Mirror,
    grab: Box<Grab>,
    from: DVec3,
    /// How far the plane has been dragged, in units of `Mirror::way`.
    d: f64,
}

#[derive(Default)]
struct Flip {
    drag: Option<Drag>,
    copy: bool,
    /// Use the surrounding axes instead of the object's own.
    parallel: bool,
}

impl Flip {
    fn planes(&self, app: &App) -> Vec<Mirror> {
        let Some(c) = Cage::of(app, &app.sel, self.parallel) else { return vec![] };
        // Stands out from the box, and is not a mere line where the box is flat.
        let stretch = c.xf.matrix3;
        let len = [0, 1, 2].map(|i| c.half()[i] * stretch.col(i).length());
        let most = len.into_iter().fold(0.0, f64::max);
        let reach = |i: usize| (len[i] * 1.15).max(most * 0.25) / stretch.col(i).length();
        let make = |i: usize| {
            let (u, v) = ((i + 1) % 3, (i + 2) % 3);
            let o = c.inner(DVec3::ZERO);
            let at = |s: f64, t: f64| c.xf.transform_point3(o + AXES[u] * (s * reach(u)) + AXES[v] * (t * reach(v)));
            Mirror { at: At::Axis(i, c), corners: [at(-1., -1.), at(1., -1.), at(1., 1.), at(-1., 1.)], color: AXIS_COLORS[i] }
        };
        (0..3).map(make).collect()
    }
    /// The plane a click would mirror at.
    fn hover(&self, app: &App, e: &Pointer) -> Option<Mirror> {
        let (f, ray) = (app.frame(), app.ray(e.pos));
        let planes = self.planes(app);
        let hit = |m: &Mirror| {
            let [a, b, c, d] = m.corners.map(|p| f.world(p));
            ray.triangle(a, b, c).or_else(|| ray.triangle(a, c, d))
        };
        let best = planes.iter().filter_map(|m| Some((hit(m)?, m))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, m)) = best {
            return Some(*m);
        }
        // Anything else that is flat will do as well.
        let n = f.normal(e.snap.n?);
        app.surface_at(e.pos)?;
        let size = f.dist(planes.first()?.corners[0], planes[0].corners[2]) * 0.3;
        let b = crate::geom::Basis::new(f.world(e.snap.p), n);
        let at = |s: f64, t: f64| f.local(b.o + (b.u * s + b.v * t) * size);
        let corners = [at(-1., -1.), at(1., -1.), at(1., 1.), at(-1., 1.)];
        Some(Mirror { at: At::Face(b.o, n), corners, color: FACE_COLOR })
    }
    fn start(&self, app: &mut App) -> Option<Box<Grab>> {
        let mut g = Grab::of(app, app.sel.clone())?;
        if self.copy {
            g.toggle_copy(app);
        }
        Some(Box::new(g))
    }
}

impl Tool for Flip {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Düzlemi tıkla: aynala · Sürükle: düzlemi taşıyıp aynala · Ok tuşları: eksen · Ctrl: kopyala · Alt: üst eksenler",
            "Click a plane to flip · Drag it to move it first · Arrows: axis · Ctrl: copy · Alt: parent axes",
        )
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let Some(mirror) = self.hover(app, e) {
            let from = app.on_plane(e.pos, &plane(&mirror)).unwrap_or(mirror.corners[0]);
            if let Some(grab) = self.start(app) {
                self.drag = Some(Drag { mirror, grab, from, d: 0.0 });
            }
        } else {
            let unit = app.unit_at(e.pos);
            if !unit.is_empty() {
                app.pick(unit, Pick::Replace);
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(g) = &mut self.drag else { return };
        if app.press.is_none_or(|q| q.distance(e.pos) <= 6.0) && g.d == 0.0 {
            return;
        }
        let f = app.frame();
        let way = g.mirror.way(&f);
        let v = f.vector(way);
        let d = if e.snap.kind.exact() {
            f.vector(e.snap.p - g.mirror.corners[0]).dot(v) / v.length_squared()
        } else {
            app.along_line(e.pos, g.from, way).unwrap_or(g.d)
        };
        g.d = d;
        let xf = g.mirror.xf(app, d);
        g.grab.set(app, xf);
    }
    fn release(&mut self, app: &mut App, _: &Pointer) {
        if let Some(mut g) = self.drag.take() {
            let xf = g.mirror.xf(app, g.d);
            g.grab.set(app, xf);
            g.grab.finish(app);
            // There is no value to correct afterwards.
            app.retypable = false;
            self.copy = false;
        }
    }
    fn arrow(&mut self, app: &mut App, axis: usize) -> bool {
        if self.drag.is_none()
            && let Some(m) = self.planes(app).get(axis).copied()
            && let Some(mut g) = self.start(app)
        {
            let xf = m.xf(app, 0.0);
            g.set(app, xf);
            g.finish(app);
            app.retypable = false;
            self.copy = false;
        }
        true
    }
    fn ctrl(&mut self, app: &mut App) {
        self.copy = !self.copy;
        if let Some(g) = &mut self.drag {
            g.grab.toggle_copy(app);
        }
    }
    fn alt(&mut self, _: &mut App) {
        self.parallel = !self.parallel;
    }
    fn cancel(&mut self, app: &mut App) {
        (self.copy, self.parallel) = Default::default();
        if let Some(mut g) = self.drag.take() {
            g.grab.abandon(app);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Mesafe", "Distance")
    }
    fn busy(&self) -> bool {
        self.drag.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { held: self.drag.as_ref().map(|d| &*d.grab), ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(g) = &self.drag {
            let by = g.mirror.way(&app.frame()) * g.d;
            draw(app, p, &Mirror { corners: g.mirror.corners.map(|c| c + by), ..g.mirror }, true);
            g.grab.draw_ghost(app, p);
            app.measured(p, e, &format!("{}{}", if self.copy { "+ " } else { "" }, app.unit.fmt(app.frame().len(by))));
            app.mark_snap(p, e);
            return;
        }
        match self.hover(app, e) {
            Some(m) => {
                draw(app, p, &m, true);
                if self.copy {
                    app.tip(p, e, "+");
                }
            }
            None => {
                let unit = app.unit_at(e.pos);
                if app.sel.is_empty() || !unit.iter().all(|i| matches!(i, Item::Edge(_))) {
                    app.tint_unit(p, &unit);
                }
            }
        }
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if self.drag.is_none() {
            self.planes(app).iter().for_each(|m| draw(app, p, m, false));
        }
    }
}

fn plane(m: &Mirror) -> crate::geom::Plane {
    let [a, b, c, _] = m.corners;
    crate::geom::Plane::new(a, (b - a).cross(c - a))
}

fn draw(app: &App, p: &Painter, m: &Mirror, hot: bool) {
    let mut mesh = Mesh::default();
    let q = m.corners.map(|c| app.project(c));
    if let [Some(a), Some(b), Some(c), Some(d)] = q {
        [a, b, c, d].into_iter().for_each(|v| mesh.colored_vertex(v, m.color.gamma_multiply(if hot { 0.38 } else { 0.16 })));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
    }
    for i in 0..4 {
        app.seg(p, m.corners[i], m.corners[(i + 1) % 4], Stroke::new(if hot { 2.5 } else { 1.2 }, m.color));
    }
}
