//! Turntable perspective camera, Z up. It lives in the world, also while a group is being edited.

use crate::geom::Ray;
use eframe::egui::{Pos2, Rect, pos2};
use glam::{DMat4, DVec3};

const FOV: f64 = 0.70; // vertical, radians

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: DVec3,
    pub yaw: f64,
    pub pitch: f64,
}

impl Default for Camera {
    fn default() -> Self {
        let mut c = Self { eye: DVec3::ZERO, yaw: 1.05, pitch: -0.45 };
        c.fit(DVec3::splat(-1.0), DVec3::new(3.5, 3.5, 2.0));
        c
    }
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
    /// Screen points per unit of tangent.
    fn focal(rect: Rect) -> f64 {
        rect.height() as f64 * 0.5 / (FOV * 0.5).tan()
    }

    pub fn project(&self, p: DVec3, rect: Rect) -> Option<Pos2> {
        let v = p - self.eye;
        let z = v.dot(self.forward());
        (z > 1e-4).then(|| {
            let k = Self::focal(rect) / z;
            let c = rect.center();
            pos2(c.x + (v.dot(self.right()) * k) as f32, c.y - (v.dot(self.up()) * k) as f32)
        })
    }
    /// Projects a segment, clipping it against the near plane.
    pub fn project_seg(&self, a: DVec3, b: DVec3, rect: Rect) -> Option<[Pos2; 2]> {
        let f = self.forward();
        let (za, zb) = ((a - self.eye).dot(f), (b - self.eye).dot(f));
        const N: f64 = 1e-3;
        let (mut a, mut b) = (a, b);
        if za < N && zb < N {
            return None;
        } else if za < N {
            a = a.lerp(b, (N - za) / (zb - za));
        } else if zb < N {
            b = b.lerp(a, (N - zb) / (za - zb));
        }
        Some([self.project(a, rect)?, self.project(b, rect)?])
    }
    pub fn ray(&self, p: Pos2, rect: Rect) -> Ray {
        let (c, k) = (rect.center(), Self::focal(rect));
        let d = self.forward() + self.right() * ((p.x - c.x) as f64 / k) + self.up() * ((c.y - p.y) as f64 / k);
        Ray { o: self.eye, d: d.normalize() }
    }
    pub fn matrix(&self, aspect: f64, near: f64, far: f64) -> DMat4 {
        DMat4::perspective_rh_gl(FOV, aspect, near, far) * DMat4::look_to_rh(self.eye, self.forward(), self.up())
    }

    /// Clip-space depth offset equal to the size of `px` pixels at any distance.
    pub fn depth_pull(near: f64, far: f64, height_px: f64, px: f64) -> f32 {
        let b = 2.0 * far * near / (far - near);
        (b * px * 2.0 * (FOV * 0.5).tan() / height_px.max(1.0)) as f32
    }

    pub fn orbit(&mut self, pivot: DVec3, dx: f64, dy: f64) {
        let v = self.eye - pivot;
        let (r, u, f) = (v.dot(self.right()), v.dot(self.up()), v.dot(self.forward()));
        self.yaw -= dx;
        self.pitch = (self.pitch - dy).clamp(-1.5706, 1.5706);
        self.eye = pivot + self.right() * r + self.up() * u + self.forward() * f;
    }
    /// Pans so that `pivot` follows the pointer.
    pub fn pan(&mut self, pivot: DVec3, dx: f64, dy: f64, rect: Rect) {
        let k = (pivot - self.eye).dot(self.forward()).abs().max(0.1) / Self::focal(rect);
        self.eye += (self.up() * dy - self.right() * dx) * k;
    }
    pub fn zoom(&mut self, pivot: DVec3, factor: f64) {
        let v = self.eye - pivot;
        let len = v.length();
        if len > 1e-9 {
            self.eye = pivot + v / len * (len * factor).clamp(0.02, 1e5);
        }
    }
    pub fn fit(&mut self, lo: DVec3, hi: DVec3) {
        let r = (hi - lo).length().max(0.1) * 0.5;
        self.eye = (lo + hi) * 0.5 - self.forward() * (r / (FOV * 0.5).sin() * 1.05);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn project_inverts_ray_and_orbit_keeps_pivot() {
        let rect = Rect::from_min_size(pos2(40., 30.), vec2(800., 600.));
        let mut c = Camera::default();
        let s = pos2(200., 450.);
        let p = c.ray(s, rect).at(7.0);
        assert!(c.project(p, rect).unwrap().distance(s) < 1e-2);
        c.orbit(p, 0.4, -0.2);
        assert!(c.project(p, rect).unwrap().distance(s) < 1e-2);
        c.zoom(p, 0.5);
        assert!(c.project(p, rect).unwrap().distance(s) < 1e-2);
        c.pan(p, 30., 10., rect);
        assert!(c.project(p, rect).unwrap().distance(s + vec2(30., 10.)) < 1e-2);
    }
}
