//! The document as it was when a tool began to change it, for pointing at while the
//! view already shows the changed one.

use super::Pointer;
use crate::app::App;
use crate::app::snap::closest;
use crate::doc::Doc;
use crate::render::{Item, Scene};
use glam::DVec3;
use std::sync::Arc;

pub struct Still {
    pub doc: Doc,
    scene: Arc<Scene>,
}

impl Still {
    pub fn new(app: &App) -> Self {
        Self { doc: app.doc.clone(), scene: app.scene.clone() }
    }
    /// The nearest face under the pointer, and the point on it. Local; `None` as a face
    /// stands for something outside the active model.
    pub fn surface(&self, app: &App, e: &Pointer, skip: u32) -> Option<(Option<u32>, DVec3, DVec3)> {
        let (ray, f) = (app.ray(e.pos), app.frame());
        let own = self.scene.raycast(&ray, |i| i == Item::Face(skip));
        let other = app.rest.raycast(&ray, |_| false);
        let h = match (own, other) {
            (Some(a), Some(b)) => if b.t < a.t * (1.0 - 1e-6) { b } else { a },
            (a, b) => a.or(b)?,
        };
        let face = if let Item::Face(i) = h.item { Some(i) } else { None };
        let n = face.and_then(|i| self.doc.model.face(i)).map_or_else(|| f.local_normal(h.n), |f| f.n);
        Some((face, f.local(ray.at(h.t)), n))
    }
    /// The edge of the active model under the pointer, unless it is hidden, and the point on it.
    pub fn edge(&self, app: &App, e: &Pointer, ok: impl Fn(u32) -> bool) -> Option<(u32, DVec3)> {
        let (m, f, ray) = (&self.doc.model, app.frame(), app.ray(e.pos));
        let mut near: Vec<(f32, u32, f64, DVec3)> = m
            .edges()
            .filter(|(i, x)| x.visible() && ok(*i))
            .filter_map(|(i, x)| {
                let (a, b) = (f.world(m.v(x.a)), f.world(m.v(x.b)));
                let [p, q] = app.camera.project_seg(a, b, app.rect)?;
                let d = closest(e.pos, p, q).distance(e.pos);
                let len = a.distance(b);
                (d < 9.0).then(|| {
                    let s = ray.closest_on_line(a, (b - a) / len).unwrap_or(0.0).clamp(0.0, len);
                    let p = a + (b - a) / len * s;
                    (d, i, p.distance(ray.o), f.local(p))
                })
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter()
            .take(8)
            .find(|x| {
                let to = f.world(x.3) - ray.o;
                let seen = crate::geom::Ray { o: ray.o, d: to.normalize() };
                let hit = self.scene.raycast(&seen, |_| false);
                hit.is_none_or(|h| h.t > x.2 * (1.0 - 1e-4) - 1e-4)
            })
            .map(|x| (x.1, x.3))
    }
}
