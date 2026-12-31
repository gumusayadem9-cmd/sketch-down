//! Inference and picking: what the pointer means.
//!
//! Scenes, camera and rays live in the world, so distances on screen and along
//! rays compare directly. Results are given in the coordinates of the group being
//! edited, whose own axes are the ones inferred and locked to.

use super::App;
use super::grab::Grab;
use crate::frame::Frame;
use crate::geom::{EPS, Plane, Ray, segment_cross};
use crate::look::FaceStyle;
use crate::render::{Hit, Item};
use eframe::egui::{Color32, Pos2};
use glam::DVec3;

pub const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];
pub const AXIS_COLORS: [Color32; 3] =
    [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 150, 70), Color32::from_rgb(40, 90, 220)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    End,
    Mid,
    Edge,
    Face,
    Axis(usize),
    Free,
}

impl Kind {
    /// The snapped point itself is meant, not just the place where the pointer's ray ends.
    /// Tools that bring the pointer into a plane of their own should project such points.
    pub fn exact(self) -> bool {
        !matches!(self, Kind::Face | Kind::Axis(_) | Kind::Free)
    }
    /// One particular point of the geometry.
    pub fn point(self) -> bool {
        matches!(self, Kind::End | Kind::Mid)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Snap {
    pub p: DVec3,
    pub kind: Kind,
    /// Normal of the surface under the pointer.
    pub n: Option<DVec3>,
}

/// What a tool wants from the inference.
#[derive(Clone, Copy, Default)]
pub struct Snapping<'a> {
    /// The point the operation started from.
    pub anchor: Option<DVec3>,
    /// Infer and lock to the axes through the anchor.
    pub axes: bool,
    /// Geometry being dragged must not attract the pointer.
    pub held: Option<&'a Grab>,
}

impl Snapping<'_> {
    fn moving(&self) -> Option<&Grab> {
        self.held.filter(|g| !g.copying())
    }
    fn skips_vert(&self, v: u32) -> bool {
        self.moving().is_some_and(|g| g.verts.contains(&v))
    }
    fn skips(&self, app: &App, i: Item) -> bool {
        self.moving().is_some_and(|g| match i {
            Item::Face(f) => app.doc.model.face(f).is_none_or(|f| f.loops.iter().flatten().any(|v| g.verts.contains(v))),
            Item::Inst(i) => g.insts.contains(&i),
            _ => false,
        })
    }
}

impl App {
    // ---- geometry under the pointer ---------------------------------------------

    pub fn frame(&self) -> Frame {
        Frame::new(self.doc.xf())
    }
    /// World distance between two points of the active model.
    pub fn dist(&self, a: DVec3, b: DVec3) -> f64 {
        self.frame().dist(a, b)
    }
    /// Screen position of an active point.
    pub fn project(&self, p: DVec3) -> Option<Pos2> {
        self.camera.project(self.frame().world(p), self.rect)
    }
    /// World ray through a screen position.
    pub fn ray(&self, pos: Pos2) -> Ray {
        self.camera.ray(pos, self.rect)
    }
    /// Where the pointer meets a plane of the active model.
    pub fn on_plane(&self, pos: Pos2, pl: &Plane) -> Option<DVec3> {
        let (f, ray) = (self.frame(), self.ray(pos));
        let t = ray.plane(&Plane::new(f.world(pl.n * pl.d), f.normal(pl.n)))?;
        let p = f.local(ray.at(t));
        (t > 0.0 && t < self.camera.farthest()).then(|| p - pl.n * pl.dist(p))
    }
    /// The multiple of `dir` that brings `p` closest to the pointer's ray.
    pub fn along_line(&self, pos: Pos2, p: DVec3, dir: DVec3) -> Option<f64> {
        let f = self.frame();
        let v = f.vector(dir);
        let k = v.length();
        // Closeness is judged in the world, where the user sees it.
        self.ray(pos).closest_on_line(f.world(p), v / k).map(|s| s / k)
    }
    /// World extent of everything visible.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        [self.scene.bounds, self.rest.bounds].into_iter().flatten().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    // ---- picking ------------------------------------------------------------------

    pub fn raycast(&self, ray: &Ray, skip: impl Fn(Item) -> bool) -> Option<Hit> {
        match (self.scene.raycast(ray, &skip), self.rest.raycast(ray, &skip)) {
            // A face drawn on a group's surface is as far away as the group; it wins.
            (Some(own), Some(other)) if other.t < own.t * (1.0 - 1e-6) - EPS => Some(other),
            (own, other) => own.or(other),
        }
    }
    fn hidden(&self, world: DVec3, skip: &impl Fn(Item) -> bool) -> bool {
        if self.look.style.sees_through() {
            return false;
        }
        let (ray, len, slack) = self.camera.sight(world);
        self.raycast(&ray, skip).is_some_and(|h| h.t < len - slack)
    }
    /// The edge under the pointer: one of the active model, or its owner when it lies elsewhere.
    pub fn edge_at(&self, pos: Pos2) -> Option<Item> {
        let (ray, f, m) = (self.ray(pos), self.frame(), &self.doc.model);
        let own = m
            .edges()
            .filter(|(_, e)| !e.soft)
            .map(|(i, e)| (Item::Edge(i), f.world(m.v(e.a)), f.world(m.v(e.b))));
        let mut c: Vec<(f32, Item, DVec3)> = own
            .chain(self.rest.edges.iter().map(|e| (e.0, e.1, e.2)))
            .filter_map(|(i, a, b)| {
                let [p, q] = self.camera.project_seg(a, b, self.rect)?;
                let d = seg_dist(pos, p, q);
                let len = a.distance(b);
                let s = ray.closest_on_line(a, (b - a) / len).unwrap_or(0.0);
                (d < 7.0).then(|| (d, i, a + (b - a) / len * s.clamp(0.0, len)))
            })
            .collect();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        c.into_iter().take(8).find(|x| !self.hidden(x.2, &|_| false)).map(|x| x.1)
    }
    pub fn surface_at(&self, pos: Pos2) -> Option<Item> {
        if self.look.style.face == FaceStyle::Wireframe {
            return None;
        }
        self.raycast(&self.ray(pos), |_| false).map(|h| h.item)
    }
    /// The active model's face under the pointer, unless something else covers it.
    pub fn face_at(&self, pos: Pos2) -> Option<u32> {
        if let Some(Item::Face(f)) = self.surface_at(pos) { Some(f) } else { None }
    }
    pub fn item_at(&self, pos: Pos2) -> Option<Item> {
        self.edge_at(pos).or_else(|| self.surface_at(pos)).filter(|i| *i != Item::Outside)
    }
    /// World point the camera moves around.
    pub fn focus(&self, pos: Pos2) -> DVec3 {
        let ray = self.ray(pos);
        if let Some(h) = self.raycast(&ray, |_| false) {
            return ray.at(h.t);
        }
        let c = self.bounds().map_or(DVec3::ZERO, |(a, b)| (a + b) * 0.5);
        self.empty_space(&ray, c)
    }
    /// The group's ground plane, or a plane facing the camera when looking at the sky. All in the world.
    fn empty_space(&self, ray: &Ray, near: DVec3) -> DVec3 {
        let f = self.frame();
        let reach = 50.0 * (1.0 + self.camera.depth(near).abs());
        let ground = Plane::new(f.world(DVec3::ZERO), f.normal(DVec3::Z));
        let facing = Plane::new(near, self.camera.forward());
        [ground, facing]
            .iter()
            .find_map(|p| ray.plane(p).filter(|t| *t > 0.0 && *t < reach))
            .map_or(near, |t| ray.at(t))
    }

    // ---- inference -------------------------------------------------------------------

    pub fn snap(&self, pos: Pos2, ctx: &Snapping) -> Snap {
        let free = self.snap_free(pos, ctx);
        let (Some(a), Some(i), true) = (ctx.anchor, self.lock, ctx.axes) else { return free };
        if let Some(p) = self.axis_meets_edge(pos, a, i, ctx) {
            return Snap { p, kind: Kind::Axis(i), n: None };
        }
        let s = match free.kind {
            Kind::Free | Kind::Axis(_) => self.along_line(pos, a, AXES[i]).unwrap_or(0.0),
            _ => (free.p - a).dot(AXES[i]),
        };
        Snap { p: a + AXES[i] * s, kind: Kind::Axis(i), n: None }
    }

    /// Hard edges tools can refer to, in the world: the active model's and those of its surroundings.
    fn snap_edges<'a>(&'a self, ctx: &'a Snapping) -> impl Iterator<Item = (DVec3, DVec3, bool)> + 'a {
        let (m, f) = (&self.doc.model, self.frame());
        let own = m
            .edges()
            .filter(|(_, e)| !e.soft && !ctx.skips_vert(e.a) && !ctx.skips_vert(e.b))
            .map(move |(_, e)| (f.world(m.v(e.a)), f.world(m.v(e.b)), e.curve));
        own.chain(self.rest.edges.iter().filter(|e| !ctx.skips(self, e.0)).map(|e| (e.1, e.2, e.3)))
    }

    /// Where the axis through `a` crosses an edge near the pointer, so lines end exactly on it.
    fn axis_meets_edge(&self, pos: Pos2, a: DVec3, axis: usize, ctx: &Snapping) -> Option<DVec3> {
        let f = self.frame();
        self.snap_edges(ctx)
            .filter_map(|(p, q, _)| {
                let [x, y] = self.camera.project_seg(p, q, self.rect)?;
                if seg_dist(pos, x, y) > 12.0 {
                    return None;
                }
                // Local, because the result has to weld there.
                let (p, q) = (f.local(p), f.local(q));
                let (s, t) = segment_cross(a, a + AXES[axis], p, q)?;
                let (c, on) = (a + AXES[axis] * s, p + (q - p) * t);
                let hits = (-1e-9..=1.0 + 1e-9).contains(&t) && c.distance(on) < EPS && s.abs() > EPS;
                let d = self.camera.project(f.world(on), self.rect)?.distance(pos);
                (hits && d < 12.0).then_some((d, on))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|x| x.1)
    }

    fn snap_free(&self, pos: Pos2, ctx: &Snapping) -> Snap {
        let (m, f, ray) = (&self.doc.model, self.frame(), self.ray(pos));
        let skip = |i: Item| ctx.skips(self, i);
        let near = |world: DVec3, r: f32| {
            self.camera.project(world, self.rect).map(|q| q.distance(pos)).filter(|d| *d < r)
        };
        // Candidates are (screen distance, local, world).
        let closest_visible = |mut c: Vec<(f32, DVec3, DVec3)>| {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.into_iter().take(8).find(|x| !self.hidden(x.2, &skip)).map(|x| x.1)
        };
        let hit = self.raycast(&ray, skip).filter(|_| self.look.style.face != FaceStyle::Wireframe);
        let n = hit.map(|h| match h.item {
            Item::Face(i) => m.face(i).map_or(DVec3::Z, |f| f.n),
            _ => f.local_normal(h.n),
        });

        // Active points are used as they are, so that they weld exactly.
        let own = m.verts().filter(|(i, _)| !ctx.skips_vert(*i)).map(|(_, p)| (p, 10.0));
        let marks = [(DVec3::ZERO, 10.0)].into_iter().chain(ctx.anchor.map(|a| (a, 6.0)));
        let mut ends: Vec<_> = own
            .chain(marks)
            .filter_map(|(p, r)| {
                let w = f.world(p);
                Some((near(w, r)?, p, w))
            })
            .collect();
        let around = self.rest.verts.iter().filter(|v| !skip(v.0));
        ends.extend(around.filter_map(|v| Some((near(v.1, 10.0)?, f.local(v.1), v.1))));
        if let Some(p) = closest_visible(ends) {
            return Snap { p, kind: Kind::End, n };
        }
        let (mut mids, mut on) = (vec![], vec![]);
        for (a, b, curve) in self.snap_edges(ctx) {
            let Some([p, q]) = self.camera.project_seg(a, b, self.rect) else { continue };
            let d = seg_dist(pos, p, q);
            if d > 8.0 {
                continue;
            }
            let c = (a + b) * 0.5;
            if !curve && let Some(d) = near(c, 8.0) {
                mids.push((d, f.local(c), c));
            }
            let len = a.distance(b);
            if let Some(s) = ray.closest_on_line(a, (b - a) / len) {
                let p = a + (b - a) / len * s.clamp(0.0, len);
                on.push((d, f.local(p), p));
            }
        }
        if let Some(p) = closest_visible(mids) {
            return Snap { p, kind: Kind::Mid, n };
        }
        let on = closest_visible(on);
        // Axis inference; an edge crossing the axis line is still respected.
        if let Some(a) = ctx.anchor
            && self.lock.is_none()
            && ctx.axes
        {
            let best = (0..3)
                .filter_map(|i| {
                    let p = a + AXES[i] * self.along_line(pos, a, AXES[i])?;
                    Some((near(f.world(p), 9.0)?, i, p))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((_, i, p)) = best {
                let p = self.axis_meets_edge(pos, a, i, ctx).unwrap_or(p);
                return Snap { p, kind: Kind::Axis(i), n };
            }
        }
        if let Some(p) = on {
            return Snap { p, kind: Kind::Edge, n };
        }
        if let Some(h) = hit {
            return Snap { p: f.local(ray.at(h.t)), kind: Kind::Face, n };
        }
        let p = self.empty_space(&ray, f.world(ctx.anchor.unwrap_or(DVec3::ZERO)));
        Snap { p: f.local(p), kind: Kind::Free, n: None }
    }
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = if d.length_sq() > 0.0 { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t).distance(p)
}
