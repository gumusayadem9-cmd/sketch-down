//! The camera: Z stays up. It lives in the world, also while a group is being edited.

use crate::geom::Ray;
use eframe::egui::{Pos2, Rect, pos2};
use glam::{DMat4, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, TAU};

const FOV: f64 = 35.0;
/// Accepted fields of view, in degrees.
pub const FOV_RANGE: std::ops::RangeInclusive<f64> = 1.0..=120.0;
/// Closest visible depth in perspective.
const NEAR: f64 = 1e-3;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Projection {
    #[default]
    Perspective,
    Parallel,
    /// Looks level, so that verticals stay parallel; `shift` moves the picture instead.
    TwoPoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    pub eye: DVec3,
    pub yaw: f64,
    pub pitch: f64,
    /// Vertical, in degrees.
    pub fov: f64,
    pub projection: Projection,
    /// World height of the picture in parallel projection, where the distance of `eye` means nothing.
    pub height: f64,
    /// Offset of the picture's centre from the line of sight, as tangents. Zero except in two-point perspective.
    pub shift: DVec2,
}

impl Default for Camera {
    fn default() -> Self {
        let mut c = Self {
            eye: DVec3::ZERO,
            yaw: 1.05,
            pitch: -0.45,
            fov: FOV,
            projection: Projection::Perspective,
            height: 5.0,
            shift: DVec2::ZERO,
        };
        c.fit(DVec3::splat(-1.0), DVec3::new(3.5, 3.5, 2.0), 1.4);
        c
    }
}

/// Corners of a box.
pub fn corners((lo, hi): (DVec3, DVec3)) -> [DVec3; 8] {
    std::array::from_fn(|i| {
        let pick = |bit: usize, a: f64, b: f64| if i & bit == 0 { a } else { b };
        DVec3::new(pick(1, lo.x, hi.x), pick(2, lo.y, hi.y), pick(4, lo.z, hi.z))
    })
}

impl Camera {
    pub fn forward(&self) -> DVec3 {
        let (s, c) = self.pitch.sin_cos();
        DVec3::new(c * self.yaw.cos(), c * self.yaw.sin(), s)
    }
    pub fn right(&self) -> DVec3 {
        DVec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0)
    }
    pub fn up(&self) -> DVec3 {
        self.right().cross(self.forward())
    }
    pub fn parallel(&self) -> bool {
        self.projection == Projection::Parallel
    }
    /// Tangent of half the field of view.
    pub fn half(&self) -> f64 {
        (self.fov.to_radians() * 0.5).tan()
    }
    /// Screen points per metre in parallel projection, else per unit of tangent.
    fn focal(&self, rect: Rect) -> f64 {
        let h = rect.height() as f64;
        if self.parallel() { h / self.height } else { h * 0.5 / self.half() }
    }
    pub fn depth(&self, p: DVec3) -> f64 {
        (p - self.eye).dot(self.forward())
    }

    /// World length that looks `points` long at the distance of `p`.
    pub fn span(&self, p: DVec3, rect: Rect, points: f64) -> f64 {
        points / self.focal(rect) * if self.parallel() { 1.0 } else { self.depth(p).abs() }
    }

    /// How far along a ray through the pointer a point on some plane may still be meant.
    pub fn farthest(&self) -> f64 {
        // A parallel ray starts well before the model.
        1e4 + if self.parallel() { 10.0 * self.height } else { 0.0 }
    }

    // ---- between world and screen -----------------------------------------------

    pub fn project(&self, p: DVec3, rect: Rect) -> Option<Pos2> {
        let v = p - self.eye;
        let z = if self.parallel() { 1.0 } else { v.dot(self.forward()) };
        (z > 1e-4).then(|| {
            let (k, c) = (self.focal(rect), rect.center());
            let x = v.dot(self.right()) / z - self.shift.x;
            let y = v.dot(self.up()) / z - self.shift.y;
            pos2(c.x + (x * k) as f32, c.y - (y * k) as f32)
        })
    }
    /// Projects a segment, clipping it against the near plane.
    pub fn project_seg(&self, a: DVec3, b: DVec3, rect: Rect) -> Option<[Pos2; 2]> {
        let (mut a, mut b) = (a, b);
        if !self.parallel() {
            let (za, zb) = (self.depth(a), self.depth(b));
            if za < NEAR && zb < NEAR {
                return None;
            } else if za < NEAR {
                a = a.lerp(b, (NEAR - za) / (zb - za));
            } else if zb < NEAR {
                b = b.lerp(a, (NEAR - zb) / (za - zb));
            }
        }
        Some([self.project(a, rect)?, self.project(b, rect)?])
    }
    pub fn ray(&self, p: Pos2, rect: Rect) -> Ray {
        let (c, k) = (rect.center(), self.focal(rect));
        let side = self.right() * ((p.x - c.x) as f64 / k + self.shift.x)
            + self.up() * ((c.y - p.y) as f64 / k + self.shift.y);
        if self.parallel() {
            Ray { o: self.eye + side, d: self.forward() }
        } else {
            Ray { o: self.eye, d: (self.forward() + side).normalize() }
        }
    }
    /// The line of sight to a point: ray, distance, and how far apart things may be there and still count as touching.
    pub fn sight(&self, p: DVec3) -> (Ray, f64, f64) {
        if self.parallel() {
            let t = self.depth(p);
            (Ray { o: p - self.forward() * t, d: self.forward() }, t, 1e-4 * (1.0 + self.height))
        } else {
            let v = p - self.eye;
            let len = v.length();
            (Ray { o: self.eye, d: v / len }, len, 1e-4 * (1.0 + len))
        }
    }

    /// Clip-space transform for an OpenGL depth range.
    pub fn matrix(&self, aspect: f64, near: f64, far: f64) -> DMat4 {
        let view = DMat4::look_to_rh(self.eye, self.forward(), self.up());
        let clip = if self.parallel() {
            let h = self.height * 0.5;
            DMat4::orthographic_rh_gl(-h * aspect, h * aspect, -h, h, near, far)
        } else {
            let mut m = DMat4::perspective_rh_gl(self.fov.to_radians(), aspect, near, far);
            let t = self.half();
            m.z_axis.x = self.shift.x / (t * aspect);
            m.z_axis.y = self.shift.y / t;
            m
        };
        clip * view
    }
    /// Near and far planes that hold the box and a good stretch of the axes.
    pub fn depth_range(&self, bounds: Option<(DVec3, DVec3)>) -> (f64, f64) {
        let (lo, hi) = bounds.unwrap_or_default();
        let (mid, rad) = ((lo + hi) * 0.5, lo.distance(hi) * 0.5);
        if self.parallel() {
            let (d, pad) = (self.depth(mid), rad + 10.0 * self.height);
            (d - pad, d + pad)
        } else {
            let d = self.eye.distance(mid);
            let near = if bounds.is_some() { ((d - rad) * 0.5).clamp(0.005, 1.0) } else { 0.05 };
            (near.min(self.eye.z.abs().max(0.1) * 0.5), (d + rad).max(1000.0) * 1.1)
        }
    }
    /// Clip-space depth offset equal to the size of `px` pixels at any distance.
    pub fn depth_pull(&self, near: f64, far: f64, height_px: f64, px: f64) -> f32 {
        let px = px / height_px.max(1.0);
        let pull = if self.parallel() {
            2.0 / (far - near) * self.height * px
        } else {
            2.0 * far * near / (far - near) * px * 2.0 * self.half()
        };
        pull as f32
    }

    // ---- movement -------------------------------------------------------------------

    pub fn orbit(&mut self, pivot: DVec3, dx: f64, dy: f64) {
        self.leave_two_point();
        let v = self.eye - pivot;
        let (r, u, f) = (v.dot(self.right()), v.dot(self.up()), v.dot(self.forward()));
        self.turn(dx, dy);
        self.eye = pivot + self.right() * r + self.up() * u + self.forward() * f;
    }
    /// Turns the head; positive is right and down.
    pub fn turn(&mut self, dx: f64, dy: f64) {
        self.leave_two_point();
        self.yaw = (self.yaw - dx).rem_euclid(TAU);
        self.pitch = (self.pitch - dy).clamp(-FRAC_PI_2, FRAC_PI_2);
    }
    /// Radians per screen point at the centre of the picture.
    pub fn angle_per_point(&self, rect: Rect) -> f64 {
        self.half() * 2.0 / (rect.height() as f64).max(1.0)
    }
    /// Pans so that `pivot` follows the pointer.
    pub fn pan(&mut self, pivot: DVec3, dx: f64, dy: f64, rect: Rect) {
        let k = 1.0 / self.focal(rect);
        if self.projection == Projection::TwoPoint {
            self.shift += DVec2::new(-dx, dy) * k;
            return;
        }
        let k = if self.parallel() { k } else { k * self.depth(pivot).abs().max(0.1) };
        self.eye += (self.up() * dy - self.right() * dx) * k;
    }
    pub fn zoom(&mut self, pivot: DVec3, factor: f64) {
        let v = self.eye - pivot;
        if self.parallel() {
            let h = (self.height * factor).clamp(1e-3, 1e6);
            self.eye = pivot + v * (h / self.height);
            self.height = h;
            return;
        }
        let len = v.length();
        if len > 1e-9 {
            self.eye = pivot + v / len * (len * factor).clamp(0.02, 1e5);
        }
    }
    /// Frames a box, keeping the direction.
    pub fn fit(&mut self, lo: DVec3, hi: DVec3, aspect: f64) {
        const MARGIN: f64 = 1.12;
        self.shift = DVec2::ZERO;
        let small = DVec3::splat(0.05 - (hi - lo).max_element().min(0.05));
        let (lo, hi) = (lo - small, hi + small);
        let mid = (lo + hi) * 0.5;
        let (r, u, f) = (self.right(), self.up(), self.forward());
        // How far each corner reaches from the middle of the picture, relative to the picture's half height.
        let reach = |p: DVec3| {
            let v = p - mid;
            (v.dot(u).abs().max(v.dot(r).abs() / aspect.max(0.05)) * MARGIN, v.dot(f))
        };
        let all = corners((lo, hi)).map(reach);
        if self.parallel() {
            self.height = all.iter().map(|c| c.0).fold(0.0, f64::max) * 2.0;
            self.eye = mid;
            self.retreat(Some((lo, hi)));
        } else {
            let t = self.half();
            let d = all.iter().map(|c| c.0 / t - c.1).fold(0.0, f64::max);
            self.eye = mid - f * d;
        }
    }
    /// In parallel projection, moves the eye in front of everything visible, without changing the
    /// picture: rays start at the eye, and nothing may be behind them.
    pub fn retreat(&mut self, bounds: Option<(DVec3, DVec3)>) {
        if self.parallel() {
            let nearest = corners(bounds.unwrap_or_default()).map(|p| self.depth(p)).into_iter().fold(f64::MAX, f64::min);
            let by = nearest - 4.0 * self.height;
            // Rounding alone must not make it another view.
            if by.abs() > 1e-9 * (self.height + nearest.abs()) {
                self.eye += self.forward() * by;
            }
        }
    }

    /// Changes the projection, keeping what lies as far away as `focus` at its size and place.
    pub fn set_projection(&mut self, p: Projection, focus: DVec3) {
        if p == self.projection {
            return;
        }
        self.leave_two_point();
        if self.parallel() {
            self.projection = Projection::Perspective;
            let d = self.height * 0.5 / self.half();
            self.eye += self.forward() * (self.depth(focus) - d);
        }
        match p {
            Projection::Perspective => {}
            Projection::Parallel => {
                self.height = 2.0 * self.half() * self.depth(focus).max(0.02);
                self.projection = p;
            }
            Projection::TwoPoint => {
                // Steep views would put the horizon absurdly far off the picture; they are tilted first.
                if self.pitch.abs() > 0.9 {
                    self.orbit(focus, 0.0, self.pitch - self.pitch.signum() * 0.6);
                }
                self.shift = DVec2::new(0.0, self.pitch.tan());
                self.pitch = 0.0;
                self.projection = p;
            }
        }
    }
    /// Back to three-point perspective, looking at the middle of the picture.
    fn leave_two_point(&mut self) {
        if self.projection == Projection::TwoPoint {
            self.yaw -= self.shift.x.atan();
            self.pitch = (self.shift.y / self.shift.x.hypot(1.0)).atan();
            self.shift = DVec2::ZERO;
            self.projection = Projection::Perspective;
        }
    }

    /// The camera a fraction `t` of the way to `to`, swinging around what each looks at,
    /// `d0` and `d1` away. Both have the same projection.
    pub fn between(&self, to: &Camera, d0: f64, d1: f64, t: f64) -> Camera {
        if t >= 1.0 {
            return *to;
        }
        let mix = |a: f64, b: f64| a + (b - a) * t;
        let grow = |a: f64, b: f64| a * (b / a).powf(t);
        let turn = (to.yaw - self.yaw + TAU * 0.5).rem_euclid(TAU) - TAU * 0.5;
        let (a, b) = (self.eye + self.forward() * d0, to.eye + to.forward() * d1);
        let mut c = Camera {
            yaw: self.yaw + turn * t,
            pitch: mix(self.pitch, to.pitch),
            fov: mix(self.fov, to.fov),
            height: grow(self.height, to.height),
            shift: self.shift.lerp(to.shift, t),
            ..*to
        };
        c.eye = a.lerp(b, t) - c.forward() * grow(d0, d1);
        c
    }

    /// Replaces a camera from a damaged file by one that can be drawn with.
    pub fn or_default(self) -> Self {
        let near = |x: f64, m: f64| x.is_finite() && x.abs() <= m;
        let ok = self.eye.is_finite()
            && self.eye.length() < 1e7
            && near(self.yaw, 1e3)
            && near(self.pitch, FRAC_PI_2)
            && FOV_RANGE.contains(&self.fov)
            && (1e-3..=1e6).contains(&self.height)
            && near(self.shift.x, 100.0)
            && near(self.shift.y, 100.0);
        if ok { self } else { Self::default() }
    }
}

/// `35`, `35deg`, `35°`, or a focal length such as `50mm` for a picture 36 mm wide.
pub fn parse_fov(s: &str) -> Option<f64> {
    let s = s.trim().to_lowercase().replace(',', ".");
    let deg = if let Some(f) = s.strip_suffix("mm") {
        let f: f64 = f.trim().parse().ok()?;
        (f > 0.0).then(|| 2.0 * (18.0 / f).atan().to_degrees())?
    } else {
        s.trim_end_matches("deg").trim_end_matches('°').trim().parse().ok()?
    };
    FOV_RANGE.contains(&deg).then_some(deg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;
    use glam::dvec3;

    const KINDS: [Projection; 3] = [Projection::Perspective, Projection::Parallel, Projection::TwoPoint];

    fn rect() -> Rect {
        Rect::from_min_size(pos2(40., 30.), vec2(800., 600.))
    }
    fn same(c: &Camera, p: DVec3, s: Pos2) {
        let q = c.project(p, rect()).unwrap();
        assert!(q.distance(s) < 1e-2, "{:?}: {q:?} != {s:?}", c.projection);
    }

    #[test]
    fn project_inverts_ray_and_movement_keeps_pivot() {
        for kind in KINDS {
            let mut c = Camera::default();
            c.set_projection(kind, dvec3(1., 1., 0.));
            let s = pos2(200., 450.);
            let p = c.ray(s, rect()).at(7.0);
            same(&c, p, s);
            c.pan(p, 30., 10., rect());
            let s = s + vec2(30., 10.);
            same(&c, p, s);
            c.zoom(p, 0.5);
            same(&c, p, s);
            // Orbiting leaves the two-point view, which swings the picture a little.
            c.set_projection(if kind == Projection::Parallel { kind } else { Projection::Perspective }, p);
            let s = c.project(p, rect()).unwrap();
            c.orbit(p, 0.4, -0.2);
            same(&c, p, s);
        }
    }

    /// What is drawn has to be where it is picked, in every projection.
    #[test]
    fn matrix_agrees_with_project() {
        let r = rect();
        for kind in KINDS {
            let mut c = Camera::default();
            c.set_projection(kind, dvec3(1., 1., 0.));
            c.pan(DVec3::ZERO, 25., -40., r);
            let bounds = Some((DVec3::splat(-1.), DVec3::splat(3.)));
            c.retreat(bounds);
            let (near, far) = c.depth_range(bounds);
            let m = c.matrix((r.width() / r.height()) as f64, near, far);
            for p in corners(bounds.unwrap()) {
                let q = m * p.extend(1.0);
                let n = q / q.w;
                assert!(n.z.abs() < 1.0);
                let s = r.center() + vec2(n.x as f32 * r.width() * 0.5, -n.y as f32 * r.height() * 0.5);
                same(&c, p, s);
                // Moving toward the viewer by one pixel's size is what `depth_pull` stands for.
                let size = if c.parallel() { c.height } else { 2.0 * c.half() * c.depth(p) } / 600.0;
                let e = m * (p - c.forward() * size).extend(1.0);
                let want = (n.z - e.z / e.w) * q.w;
                let got = c.depth_pull(near, far, 600.0, 1.0) as f64;
                assert!((got / want - 1.0).abs() < 0.02, "{kind:?} {got} {want}");
                let (ray, t, _) = c.sight(p);
                assert!(ray.at(t).distance(p) < 1e-9);
            }
        }
    }

    #[test]
    fn changing_projection_keeps_the_picture() {
        let mut c = Camera::default();
        let centre = rect().center();
        let focus = c.ray(centre, rect()).at(6.0);
        let side = focus + c.right() * 0.5;
        let s = c.project(side, rect()).unwrap();
        c.set_projection(Projection::Parallel, focus);
        same(&c, focus, centre);
        same(&c, side, s);
        c.retreat(Some((DVec3::ZERO, DVec3::splat(9.))));
        same(&c, side, s);
        c.set_projection(Projection::Perspective, focus);
        same(&c, focus, centre);
        same(&c, side, s);
        c.set_projection(Projection::TwoPoint, focus);
        same(&c, focus, centre);
        // Verticals are vertical.
        let (a, b) = (c.project(side, rect()).unwrap(), c.project(side + DVec3::Z, rect()).unwrap());
        assert!((a.x - b.x).abs() < 1e-3 && a.y > b.y);
        c.set_projection(Projection::Parallel, focus);
        same(&c, focus, centre);
        // Even straight from above, two-point perspective keeps what was looked at in the middle.
        c.set_projection(Projection::Perspective, focus);
        c.orbit(focus, 0.0, 9.0);
        assert!(c.pitch < -1.5);
        c.set_projection(Projection::TwoPoint, focus);
        same(&c, focus, centre);
        assert!(c.shift.length() < 1.0);
    }

    #[test]
    fn fit_shows_the_whole_box() {
        let b = (dvec3(-3., 2., 0.), dvec3(9., 3., 4.));
        for kind in [Projection::Perspective, Projection::Parallel] {
            for (yaw, pitch) in [(1.0, -0.5), (0.0, 0.0), (FRAC_PI_2, -FRAC_PI_2), (FRAC_PI_2, FRAC_PI_2)] {
                let mut c = Camera { yaw, pitch, projection: kind, ..Camera::default() };
                c.fit(b.0, b.1, 800. / 600.);
                let on: Vec<Pos2> = corners(b).iter().map(|p| c.project(*p, rect()).unwrap()).collect();
                assert!(on.iter().all(|q| rect().contains(*q)), "{kind:?} {yaw} {pitch}");
                let gap = on.iter().map(|q| (q.x - 40.).min(840. - q.x).min(q.y - 30.).min(630. - q.y)).fold(f32::MAX, f32::min);
                assert!(gap < 45.0, "loose: {gap}");
            }
        }
        // A single point still gives a usable view.
        let mut c = Camera::default();
        c.fit(DVec3::ONE, DVec3::ONE, 1.0);
        assert!(c.depth(DVec3::ONE) > 0.05);
    }

    #[test]
    fn transitions_start_and_end_exactly() {
        let a = Camera::default();
        let mut b = Camera { yaw: 6.2, pitch: 0.0, ..a };
        b.fit(DVec3::ZERO, DVec3::ONE, 1.0);
        let (d0, d1) = (a.depth(DVec3::ZERO), b.depth(DVec3::ZERO));
        assert!(a.between(&b, d0, d1, 0.0).eye.distance(a.eye) < 1e-9);
        assert_eq!(a.between(&b, d0, d1, 1.0), b);
        assert!(a.between(&b, d0, d1, 1.0 - 1e-9).eye.distance(b.eye) < 1e-6);
        // The short way round.
        assert!(a.between(&b, d0, d1, 0.5).yaw < a.yaw);
    }

    #[test]
    fn field_of_view_input() {
        assert_eq!(parse_fov("35"), Some(35.0));
        assert_eq!(parse_fov("35,5deg"), Some(35.5));
        assert!((parse_fov("50mm").unwrap() - 39.6).abs() < 0.01);
        assert_eq!(parse_fov("0"), None);
        assert_eq!(parse_fov("0mm"), None);
        assert_eq!(parse_fov("200"), None);
    }

    #[test]
    fn damaged_cameras_are_replaced() {
        assert_eq!(Camera { fov: 0.0, ..Camera::default() }.or_default(), Camera::default());
        assert_eq!(Camera { eye: DVec3::splat(1e300), ..Camera::default() }.or_default(), Camera::default());
        let c = Camera { fov: 60.0, ..Camera::default() };
        assert_eq!(c.or_default(), c);
        assert_eq!(serde_json::from_str::<Camera>("{}").unwrap(), Camera::default());
    }
}
