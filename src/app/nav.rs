//! Moving the camera: dragging and the wheel, commands, smooth transitions, and the way back.

use super::App;
use super::selection::Parts;
use super::snap::Snap;
use super::tools::navigate;
use crate::camera::{Camera, FOV_RANGE, Projection, corners};
use crate::geom::Ray;
use eframe::egui::{self, Context, PointerButton, Rect};
use glam::DVec3;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

/// Seconds a standard view or a zoom takes to arrive.
const QUICK: f64 = 0.35;

pub struct Nav {
    /// Views to go back to, and those gone back from.
    past: Vec<Camera>,
    future: Vec<Camera>,
    fly: Option<Fly>,
    /// When the wheel last turned: a burst of steps counts as one movement.
    wheel: f64,
    /// A drag is moving the camera; the pointer's inference stands still meanwhile.
    pub dragging: bool,
    pub held: Option<Snap>,
    /// Of the walking tools, in metres.
    pub eye_height: f64,
}

impl Default for Nav {
    fn default() -> Self {
        Self { past: vec![], future: vec![], fly: None, wheel: -1.0, dragging: false, held: None, eye_height: 1.68 }
    }
}

struct Fly {
    from: Camera,
    to: Camera,
    /// How far away what each end looks at is.
    reach: [f64; 2],
    start: Option<f64>,
    seconds: f64,
}

impl App {
    // ---- pointer ----------------------------------------------------------------------

    pub fn navigate(&mut self, ui: &egui::Ui, r: &egui::Response) {
        let (delta, mods, scroll, zoom, time) =
            ui.input(|i| (i.pointer.delta(), i.modifiers, i.smooth_scroll_delta().y, i.zoom_delta(), i.time));
        let (dx, dy) = (delta.x as f64, delta.y as f64);
        let by = |b| r.dragged_by(b);
        let left = by(PointerButton::Primary);
        let mid = by(PointerButton::Middle) || by(PointerButton::Secondary);
        let both = mid && ui.input(|i| i.pointer.primary_down());
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            // The zoom tool works about the middle of the picture.
            let middle = left && self.tool_is(&navigate::ZOOM);
            self.pivot = self.focus(if middle { self.rect.center() } else { p });
        }
        let tool = |app: &Self, info| left && !mid && app.tool_is(info);
        let was = std::mem::take(&mut self.nav.dragging);
        let own = [&navigate::ORBIT, &navigate::PAN, &navigate::ZOOM, &navigate::LOOK];
        if mid || own.into_iter().any(|t| tool(self, t)) {
            self.nav.dragging = true;
            if !was {
                self.remember_view();
            }
            if (mid && (mods.shift || both)) || tool(self, &navigate::PAN) {
                self.camera.pan(self.pivot, dx, dy, self.rect);
            } else if mid || tool(self, &navigate::ORBIT) {
                self.camera.orbit(self.pivot, dx * 0.007, dy * 0.007);
            } else if tool(self, &navigate::LOOK) {
                self.stand();
                let k = self.camera.angle_per_point(self.rect);
                self.camera.turn(dx * k, dy * k);
            } else if mods.shift && !self.camera.parallel() {
                let fov = self.camera.fov * (dy * 0.004).exp();
                self.camera.fov = fov.clamp(*FOV_RANGE.start(), *FOV_RANGE.end());
            } else {
                self.camera.zoom(self.pivot, (dy * 0.008).exp());
            }
        }
        if let Some(p) = r.hover_pos() {
            let f = (-scroll as f64 * 0.004).exp() / zoom as f64;
            if (f - 1.0).abs() > 1e-6 {
                if time - std::mem::replace(&mut self.nav.wheel, time) > 0.6 {
                    self.remember_view();
                }
                self.nav.fly = None;
                self.camera.zoom(self.focus(p), f);
            }
            if r.double_clicked_by(PointerButton::Middle) {
                let (at, mut c) = (self.focus(p), self.camera);
                c.eye += at - c.eye - c.forward() * c.depth(at);
                self.fly_to(c, QUICK);
            }
        }
        self.steady();
    }

    /// Goes on with a transition under way.
    pub fn advance_view(&mut self, ctx: &Context) {
        if let Some(f) = &mut self.nav.fly {
            let now = ctx.input(|i| i.time);
            let t = ((now - *f.start.get_or_insert(now)) / f.seconds).clamp(0.0, 1.0);
            self.camera = f.from.between(&f.to, f.reach[0], f.reach[1], t * t * (3.0 - 2.0 * t));
            if t >= 1.0 {
                self.nav.fly = None;
            }
            ctx.request_repaint();
            self.steady();
        }
    }
    pub fn flying(&self) -> bool {
        self.nav.fly.is_some()
    }

    // ---- going somewhere ----------------------------------------------------------------

    /// Notes the present view as one to come back to, just before leaving it.
    pub fn remember_view(&mut self) {
        let now = self.nav.fly.take().map_or(self.camera, |f| f.to);
        if self.nav.past.last() != Some(&now) {
            self.nav.past.push(now);
        }
        if self.nav.past.len() > 100 {
            self.nav.past.remove(0);
        }
        self.nav.future.clear();
    }
    pub fn fly_to(&mut self, to: Camera, seconds: f64) {
        self.remember_view();
        self.fly(to, seconds);
    }
    fn fly(&mut self, to: Camera, seconds: f64) {
        let middle = self.bounds().map_or(DVec3::ZERO, |(a, b)| (a + b) * 0.5);
        let mut from = self.camera;
        from.set_projection(to.projection, middle);
        let reach = |c: &Camera| Some(c.depth(middle)).filter(|d| *d > 0.1).unwrap_or(1.0);
        self.nav.fly = Some(Fly { from, to, reach: [reach(&from), reach(&to)], start: None, seconds });
        // Without a window there is nobody to watch.
        if self.renderer.is_none() {
            self.nav.fly = None;
            self.camera = to;
            self.steady();
        }
    }
    pub fn can_go(&self, back: bool) -> bool {
        !if back { &self.nav.past } else { &self.nav.future }.is_empty()
    }
    /// The previous or the next view.
    pub fn go(&mut self, back: bool) {
        let now = self.nav.fly.take().map_or(self.camera, |f| f.to);
        let (from, to) = if back { (&mut self.nav.past, &mut self.nav.future) } else { (&mut self.nav.future, &mut self.nav.past) };
        // Skip entries that would change nothing.
        while let Some(c) = from.pop() {
            if c != now {
                to.push(now);
                self.fly(c, QUICK);
                return;
            }
        }
    }
    /// A different document has no views to go back to.
    pub fn forget_views(&mut self) {
        self.nav = Nav { eye_height: self.nav.eye_height, ..Nav::default() };
    }
    /// In parallel projection, keeps everything in front of the eye.
    pub fn steady(&mut self) {
        self.camera.retreat(self.bounds());
    }

    // ---- commands -------------------------------------------------------------------------

    fn framed(&self, mut c: Camera, b: Option<(DVec3, DVec3)>) -> Camera {
        let (lo, hi) = b.unwrap_or((DVec3::splat(-1.0), DVec3::new(3.5, 3.5, 2.0)));
        if c.projection == Projection::TwoPoint {
            c.set_projection(Projection::Perspective, (lo + hi) * 0.5);
        }
        c.fit(lo, hi, aspect(self.rect));
        c
    }
    /// Shows everything, at once.
    pub fn fit(&mut self) {
        if self.stale || self.stale_rest {
            self.rebuild();
        }
        self.nav.fly = None;
        self.camera = self.framed(self.camera, self.bounds());
        self.steady();
    }
    pub fn zoom_extents(&mut self) {
        self.fly_to(self.framed(self.camera, self.bounds()), QUICK);
    }
    pub fn zoom_selection(&mut self) {
        if let Some(b) = self.selection_bounds() {
            self.fly_to(self.framed(self.camera, Some(b)), QUICK);
        }
    }
    /// Flies to where a box in the world fills the view.
    pub fn go_to(&mut self, b: (DVec3, DVec3)) {
        self.fly_to(self.framed(self.camera, Some(b)), QUICK);
    }
    fn selection_bounds(&self) -> Option<(DVec3, DVec3)> {
        let f = self.frame();
        let own = self.item_verts(&self.sel).into_iter().map(|v| self.doc.model.v(v));
        let boxes = Parts::of(&self.sel).insts.into_iter().filter_map(|i| self.doc.inst_bounds(i as usize));
        let all = own.chain(boxes.flat_map(corners)).map(|p| f.world(p));
        all.fold(None, |b, p| Some(b.map_or((p, p), |(l, h): (DVec3, DVec3)| (l.min(p), h.max(p)))))
    }
    /// How far the scene's axes are turned about the vertical: fronts and sides are theirs.
    fn heading(&self) -> f64 {
        let x = self.doc.root().matrix3.x_axis;
        x.y.atan2(x.x)
    }
    /// A standard view as the scene's axes have it.
    pub fn axis_view(&mut self, yaw: f64, pitch: f64) {
        self.view(yaw + self.heading(), pitch);
    }
    /// A view of everything, in the projection already in use.
    pub fn view(&mut self, yaw: f64, pitch: f64) {
        let mut c = self.camera;
        if c.projection == Projection::TwoPoint {
            c.set_projection(Projection::Perspective, DVec3::ZERO);
        }
        (c.yaw, c.pitch) = (yaw, pitch);
        self.fly_to(self.framed(c, self.bounds()), QUICK);
    }
    /// From above the corner nearest to the present view, with all axes equally foreshortened.
    pub fn iso_view(&mut self) {
        let yaw = ((self.camera.yaw - self.heading() - FRAC_PI_4) / FRAC_PI_2).round() * FRAC_PI_2 + FRAC_PI_4;
        self.axis_view(yaw, -(0.5f64.sqrt().atan()));
    }
    pub fn set_projection(&mut self, p: Projection) {
        if p != self.camera.projection {
            self.remember_view();
            let c = self.rect.center();
            let hit = self.raycast(&self.ray(c), |_| false).map(|h| self.ray(c).at(h.t));
            let focus = hit.or(self.bounds().map(|(a, b)| (a + b) * 0.5));
            self.camera.set_projection(p, focus.unwrap_or_else(|| self.focus(c)));
            self.steady();
        }
    }
    /// Makes the part of the picture inside `r` fill it.
    pub fn zoom_window(&mut self, r: Rect) {
        let k = (r.width() / self.rect.width()).max(r.height() / self.rect.height()) as f64;
        let (at, mut c) = (self.focus(r.center()), self.camera);
        if c.projection == Projection::TwoPoint {
            c.set_projection(Projection::Perspective, at);
        }
        let d = c.depth(at);
        // First to the middle, then closer.
        c.eye = at - c.forward() * d;
        c.zoom(at, k.clamp(1e-3, 1.0));
        self.fly_to(c, QUICK);
    }

    // ---- being inside the model -----------------------------------------------------------

    /// Looking around needs an eye that is somewhere.
    pub fn stand(&mut self) {
        if self.camera.parallel() {
            let c = self.rect.center();
            self.camera.set_projection(Projection::Perspective, self.focus(c));
        }
    }
    /// Height of the floor below a world point: whatever surface is there, else the ground.
    pub fn floor(&self, p: DVec3) -> f64 {
        let hit = self.raycast(&Ray { o: p, d: -DVec3::Z }, |_| false);
        hit.map_or(p.z.min(0.0), |h| p.z - h.t)
    }
    /// Sets how high above the floor the walking tools hold the eye.
    pub fn set_eye_height(&mut self, h: f64) -> bool {
        let ok = (0.05..=1000.0).contains(&h);
        if ok {
            self.nav.eye_height = h;
        }
        ok
    }
}

fn aspect(r: Rect) -> f64 {
    (r.width() / r.height().max(1.0)) as f64
}
