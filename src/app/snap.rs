//! Inference and picking: what the pointer means.
//!
//! Scenes, camera and rays live in the world, so distances on screen and along
//! rays compare directly. Results are given in the coordinates of the group being
//! edited, whose own axes are the ones inferred and locked to.
//!
//! This file finds the geometry under the pointer and decides between inferences;
//! `infer` knows the lines and planes the pointer can be guided by.

use super::App;
use super::grab::Grab;
use super::infer::{Bound, Rail};
use super::tools::Pointer;
use crate::frame::Frame;
use crate::geom::{EPS, Plane, Ray, segment_cross};
use crate::look::FaceStyle;
use crate::render::{Hit, Item};
use eframe::egui::{Color32, Pos2, Rect, vec2};
use glam::DVec3;

pub const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];
pub const AXIS_COLORS: [Color32; 3] =
    [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 150, 70), Color32::from_rgb(40, 90, 220)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    End,
    Mid,
    /// Half way along an arc.
    ArcMid,
    /// Centre of a circle, arc or polygon whose rim was hovered before.
    Center,
    /// Where an edge crosses another edge or a face.
    Cross,
    Edge,
    Face,
    /// On the axis through the anchor.
    Axis(usize),
    /// In line, along an axis, with a point hovered before.
    From(usize),
    /// On a line through the anchor that relates to an edge, face or point hovered before.
    Along(Rel),
    Free,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rel {
    Parallel,
    Perpendicular,
    /// Continues the edge.
    Extension,
    /// At right angles to a face.
    Normal,
    /// Touches a circle or arc.
    Tangent,
    /// Towards a point, kept with Shift.
    Through,
}

impl Kind {
    /// The snapped point itself is meant, not just the place where the pointer's ray ends.
    /// Tools that bring the pointer into a plane of their own should use `App::onto`.
    pub fn exact(self) -> bool {
        self.point() || self == Kind::Edge
    }
    /// One particular point of the geometry.
    pub fn point(self) -> bool {
        matches!(self, Kind::End | Kind::Mid | Kind::ArcMid | Kind::Center | Kind::Cross)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Snap {
    pub p: DVec3,
    pub kind: Kind,
    /// Normal of the surface under the pointer.
    pub n: Option<DVec3>,
    /// What the inference is based on.
    pub via: Via,
}

/// Details of an inference, mostly for showing it. Points are active ones.
#[derive(Clone, Copy, Debug, Default)]
pub struct Via {
    /// Owner of the geometry found, unless that is the active model.
    pub owner: Option<Item>,
    /// The edge it is on or refers to.
    pub edge: Option<[DVec3; 2]>,
    /// An edge under the pointer, whether or not it has any part in this.
    pub under: Option<[DVec3; 2]>,
    /// The active face it is on or refers to.
    pub face: Option<u32>,
    /// Points hovered before that it is in line with, and the axis along which, or `infer::ALONG`.
    pub from: [Option<(DVec3, usize)>; 2],
    /// The line it is on, as a point and a direction.
    pub rail: Option<(DVec3, DVec3)>,
    /// The one of the round things hovered before that it touches.
    pub rim: Option<usize>,
    /// It is on a guide or an axis.
    pub guide: Option<Guide>,
    /// The line or plane is locked.
    pub locked: bool,
    /// Point of the geometry under the pointer that was brought onto what is locked.
    pub foot: Option<DVec3>,
}

/// A line without ends that is there to be snapped to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Guide {
    Line,
    Axis(usize),
}

/// What a tool wants from the inference.
#[derive(Clone, Copy, Default)]
pub struct Snapping<'a> {
    /// The point the operation started from.
    pub anchor: Option<DVec3>,
    /// Infer and lock to lines through the anchor, such as the axes.
    pub axes: bool,
    /// Geometry being dragged must not attract the pointer.
    pub held: Option<&'a Grab>,
    /// The axes can be snapped to like guides.
    pub on_axes: bool,
}

impl Snapping<'_> {
    fn moving(&self) -> Option<&Grab> {
        self.held.filter(|g| !g.copying())
    }
    pub fn skips_vert(&self, v: u32) -> bool {
        self.moving().is_some_and(|g| g.verts.contains(&v))
    }
    fn skips(&self, app: &App, i: Item) -> bool {
        self.moving().is_some_and(|g| match i {
            Item::Face(f) => app.doc.model.face(f).is_none_or(|f| f.loops.iter().flatten().any(|v| g.verts.contains(v))),
            Item::Inst(i) => g.insts.contains(&i),
            Item::Note(i) => g.notes.contains(&i),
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
    /// The pointer's place on a plane. Geometry it has snapped to is projected; a line it is
    /// guided by counts only where that keeps it near the pointer.
    pub fn onto(&self, e: &Pointer, pl: &Plane) -> Option<DVec3> {
        let flat = e.snap.p - pl.n * pl.dist(e.snap.p);
        let here = || self.project(flat).is_some_and(|q| q.distance(e.pos) < AROUND);
        let snapped = match e.snap.kind {
            Kind::From(_) | Kind::Along(_) => here(),
            k => k.exact(),
        };
        if snapped { Some(flat) } else { self.on_plane(e.pos, pl) }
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
        nearer(self.scene.raycast(ray, &skip), self.rest.raycast(ray, &skip))
    }
    /// The edge under the pointer: one of the active model, or its owner when it lies elsewhere.
    pub fn edge_at(&self, pos: Pos2) -> Option<Item> {
        let ctx = Snapping::default();
        let probe = Probe::new(self, pos, &ctx);
        // What cannot be picked must not keep what lies next to it from being so.
        let mut near = probe.edges.iter().filter(|e| e.d < 7.0 && e.owner != Some(Item::Outside)).take(8);
        near.find(|e| !probe.covered(e.at)).map(|e| e.owner.unwrap_or(Item::Edge(e.id)))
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
        let drawn = self.sign_at(pos).or_else(|| self.edge_at(pos)).or_else(|| self.section_at(pos)).or_else(|| self.surface_at(pos));
        drawn.filter(|i| *i != Item::Outside)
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
        let probe = Probe::new(self, pos, ctx);
        let mut base = Base::new(&probe);
        base.n = self.held_normal(ctx).or(base.n);
        let mut s = self.decide(pos, ctx, &probe, &base);
        s.via.under = base.edge.and_then(|e| e.via.edge);
        // In steps of a length, unless the pointer is on something.
        if let Some(a) = ctx.anchor.filter(|_| ctx.axes && self.unit.snap_length)
            && !s.kind.exact()
            && s.via.under.is_none()
            && s.via.foot.is_none()
            && (s.kind != Kind::Face || s.n.is_some_and(|n| (s.p - a).dot(n).abs() < EPS))
        {
            let (f, d) = (self.frame(), s.p - a);
            s.p = f.along(d, self.unit.round(f.len(d))).map_or(s.p, |d| a + d);
        }
        s
    }
    fn decide(&self, pos: Pos2, ctx: &Snapping, probe: &Probe, base: &Base) -> Snap {
        match self.bound(ctx, base.n) {
            Some(Bound::Rail(r)) => return probe.on_locked_rail(r, base),
            Some(Bound::Plane(pl, mut via)) => {
                let found = base.point.or(base.edge);
                (via.locked, via.foot) = (true, found.map(|s| s.p));
                let p = found.map(|s| s.p - pl.n * pl.dist(s.p)).or_else(|| self.on_plane(pos, &pl));
                let p = p.unwrap_or(pl.n * pl.d);
                return Snap { p, kind: Kind::Face, n: Some(pl.n), via };
            }
            None => {}
        }
        if let Some(mut s) = base.point {
            if let Some(a) = ctx.anchor.filter(|a| ctx.axes && self.infer.relations() && a.distance(s.p) > EPS) {
                let touching = self.tangents(a).into_iter().find(|(r, t)| t.distance(s.p) < EPS || r.foot(&self.frame(), s.p).distance(s.p) < EPS);
                s.via.rim = touching.and_then(|(r, _)| r.via.rim);
            }
            return Snap { n: base.n, ..s };
        }
        let guided = |rails: Vec<(Rail, f32)>| {
            let near = rails.into_iter().filter_map(|(r, bias)| {
                let p = r.o + r.d * self.along_line(pos, r.o, r.d)?;
                // Where there still is an edge, nothing is continued.
                if let (Kind::Along(Rel::Extension), Some([a, b])) = (r.kind, r.via.edge)
                    && (p - a).dot(p - b) < 0.0
                {
                    return None;
                }
                Some((probe.near(self.frame().world(p), 9.0)? + bias, r, p))
            });
            let (_, r, p) = near.min_by(|x, y| x.0.total_cmp(&y.0))?;
            Some(probe.on_rail(r, base).unwrap_or(r.snap(p, base.n_at(p))))
        };
        // An edge crossing the line is still respected.
        if let Some(s) = guided(self.axis_rails(ctx)) {
            return s;
        }
        if let Some(s) = probe.square_to_edge() {
            return Snap { n: base.n, ..s };
        }
        if let Some(s) = guided(self.other_rails(ctx, base.n)) {
            return s;
        }
        if let Some(s) = base.edge {
            return Snap { n: base.n, ..s };
        }
        let f = self.frame();
        if let Some(h) = base.hit {
            let mut via = Via::default();
            match h.item {
                Item::Face(i) => via.face = Some(i),
                other => via.owner = Some(other),
            }
            return Snap { p: f.local(probe.ray.at(h.t)), kind: Kind::Face, n: base.n, via };
        }
        let p = self.empty_space(&probe.ray, f.world(ctx.anchor.unwrap_or(DVec3::ZERO)));
        Snap { p: f.local(p), kind: Kind::Free, n: base.n, via: Via::default() }
    }
}

/// A face drawn on a group's surface is as far away as the group; it wins.
fn nearer(own: Option<Hit>, other: Option<Hit>) -> Option<Hit> {
    match (own, other) {
        (Some(a), Some(b)) if b.t < a.t * (1.0 - 1e-6) - EPS => Some(b),
        (a, b) => a.or(b),
    }
}

/// An edge close to the pointer, in the world.
struct Near {
    /// Distance on screen.
    d: f32,
    id: u32,
    owner: Option<Item>,
    a: DVec3,
    b: DVec3,
    /// Part of a curve.
    curve: bool,
    /// The point of it that is under the pointer.
    at: DVec3,
    guide: Option<Guide>,
}

/// Everything around the pointer's ray, collected once so that the many questions
/// an inference asks need not go through the whole scene again.
struct Probe<'a> {
    app: &'a App,
    ctx: &'a Snapping<'a>,
    f: Frame,
    pos: Pos2,
    ray: Ray,
    /// World size of the neighbourhood at the ray's origin, and its growth along the ray.
    reach: (f64, f64),
    /// Nearest first.
    edges: Vec<Near>,
    tris: Vec<(Item, [DVec3; 3])>,
}

/// How far from the pointer, in screen points, anything can matter.
const AROUND: f32 = 14.0;

impl<'a> Probe<'a> {
    fn new(app: &'a App, pos: Pos2, ctx: &'a Snapping<'a>) -> Self {
        let ray = app.ray(pos);
        let sides = [vec2(AROUND, 0.0), vec2(0.0, AROUND)].map(|v| app.ray(pos + v));
        let start: f64 = sides.iter().map(|r| r.o.distance(ray.o)).sum();
        let grow: f64 = sides.iter().map(|r| r.at(1.0).distance(ray.at(1.0))).sum::<f64>() - start;
        let mut s = Self {
            app,
            ctx,
            f: app.frame(),
            pos,
            ray,
            reach: (start, grow),
            edges: vec![],
            tris: vec![],
        };
        s.collect();
        s
    }
    /// World size of the neighbourhood at `t` along the ray.
    fn reach_at(&self, t: f64) -> f64 {
        self.reach.0 + self.reach.1 * t.max(0.0)
    }
    /// False only for spheres that are certainly out of the neighbourhood.
    fn touches(&self, c: DVec3, r: f64) -> bool {
        let v = c - self.ray.o;
        let t = v.dot(self.ray.d);
        let lim = r + self.reach_at(t + r);
        t > -r && v.length_squared() - t * t <= lim * lim
    }
    fn collect(&mut self) {
        let (app, ctx, m) = (self.app, self.ctx, &self.app.doc.model);
        let mut edges = vec![];
        let mut add = |id, owner: Option<Item>, a: DVec3, b: DVec3, curve: bool, guide: Option<Guide>| {
            if !self.touches((a + b) * 0.5, a.distance(b) * 0.5) {
                return;
            }
            let Some([p, q]) = app.camera.project_seg(a, b, app.rect) else { return };
            let on = closest(self.pos, p, q);
            let d = on.distance(self.pos);
            if d > AROUND {
                return;
            }
            let held = match owner {
                Some(o) => ctx.skips(app, o),
                None => guide.is_none() && m.edge(id).is_none_or(|e| ctx.skips_vert(e.a) || ctx.skips_vert(e.b)),
            };
            if !held {
                let len = a.distance(b);
                let s = app.ray(on).closest_on_line(a, (b - a) / len).unwrap_or(0.0);
                edges.push(Near { d, id, owner, a, b, curve, at: a + (b - a) / len * s.clamp(0.0, len), guide });
            }
        };
        app.scene.own_edges.iter().for_each(|e| add(e.0, None, e.1, e.2, m.edge(e.0).is_some_and(|e| e.curve), None));
        for s in [&app.scene, &app.rest] {
            s.edges.iter().for_each(|e| add(0, Some(e.0), e.1, e.2, e.3, None));
            s.guides.iter().for_each(|e| add(0, Some(e.0), e.1, e.2, false, Some(Guide::Line)));
        }
        if ctx.on_axes {
            let (o, xf) = (self.f.world(DVec3::ZERO), self.f.guides());
            for (i, a) in AXES.into_iter().enumerate() {
                let d = xf.transform_vector3(a) * 1000.0;
                add(u32::MAX, None, o - d, o + d, false, Some(Guide::Axis(i)));
            }
        }
        edges.sort_by(|a, b| a.d.total_cmp(&b.d));
        let mut tris = vec![];
        for (i, t) in app.scene.pick.iter().chain(&app.rest.pick) {
            let c = (t[0] + t[1] + t[2]) / 3.0;
            let r = t.iter().map(|v| v.distance_squared(c)).fold(0.0, f64::max).sqrt();
            if self.touches(c, r) && !ctx.skips(app, *i) {
                tris.push((*i, *t));
            }
        }
        (self.edges, self.tris) = (edges, tris);
    }

    /// Distance on screen from the pointer to a world point, if below `r`.
    fn near(&self, world: DVec3, r: f32) -> Option<f32> {
        self.app.camera.project(world, self.app.rect).map(|q| q.distance(self.pos)).filter(|d| *d < r)
    }
    fn cast(&self, ray: &Ray) -> Option<Hit> {
        let (mut own, mut other): (Option<Hit>, Option<Hit>) = (None, None);
        for (item, [a, b, c]) in &self.tris {
            let best = if matches!(item, Item::Face(_)) { &mut own } else { &mut other };
            if let Some(t) = ray.triangle(*a, *b, *c)
                && best.is_none_or(|h| t < h.t)
            {
                *best = Some(Hit { t, item: *item, n: (*b - *a).cross(*c - *a).normalize_or(DVec3::Z) });
            }
        }
        nearer(own, other)
    }
    /// Whether something lies in front of a point of the neighbourhood.
    fn covered(&self, world: DVec3) -> bool {
        if self.app.look.style.sees_through() {
            return false;
        }
        let (ray, len, slack) = self.app.camera.sight(world);
        self.cast(&ray).is_some_and(|h| h.t < len - slack)
    }
    /// Endpoints in active coordinates; those of the active model as they are, so that results weld exactly.
    fn local(&self, e: &Near) -> [DVec3; 2] {
        let m = &self.app.doc.model;
        match m.edge(e.id) {
            Some(own) if e.owner.is_none() && e.guide.is_none() => [m.v(own.a), m.v(own.b)],
            _ => [self.f.local(e.a), self.f.local(e.b)],
        }
    }
    /// Where the line crosses faces near the pointer: distance on screen and world point.
    fn pierced(&self, o: DVec3, dir: DVec3, r: f32) -> impl Iterator<Item = (f32, DVec3)> + '_ {
        self.tris.iter().filter_map(move |(_, [a, b, c])| {
            let n = (*b - *a).cross(*c - *a).normalize_or_zero();
            let k = n.dot(dir);
            // Lines within the face do not cross it.
            if k.abs() < 1e-6 {
                return None;
            }
            let p = o + dir * (n.dot(*a - o) / k);
            let d = self.near(p, r)?;
            Ray { o: p - n, d: n }.triangle(*a, *b, *c)?;
            (!self.covered(p)).then_some((d, p))
        })
    }

    // ---- along a line ---------------------------------------------------------------

    /// The place on the line where it meets an edge, a face or the level of a point hovered before.
    fn on_rail(&self, r: Rail, base: &Base) -> Option<Snap> {
        let gap = EPS / r.d.length();
        let edges = self.edges.iter().filter(|e| e.d < 12.0).filter_map(|e| {
            let [p, q] = self.local(e);
            let (s, t) = segment_cross(r.o, r.o + r.d, p, q)?;
            let on = p + (q - p) * t;
            let hits = (-1e-9..=1.0 + 1e-9).contains(&t) && r.at(s).distance(on) < EPS && s.abs() > gap;
            let hits = hits && !self.app.cut_away(self.f.world(on));
            hits.then_some((self.near(self.f.world(on), 12.0)?, on))
        });
        if let Some((_, p)) = edges.min_by(|x, y| x.0.total_cmp(&y.0)) {
            return Some(r.snap(p, base.n_at(p)));
        }
        let (o, dir) = (self.f.world(r.o), self.f.vector(r.d).normalize());
        let faces = self.pierced(o, dir, 8.0).filter(|x| x.1.distance(o) > EPS);
        if let Some((_, p)) = faces.min_by(|x, y| x.0.total_cmp(&y.0)) {
            let p = r.foot(&self.f, self.f.local(p));
            return Some(r.snap(p, base.n_at(p)));
        }
        let level = self.app.levels(r).filter_map(|(q, axis, p)| {
            Some((self.near(self.f.world(p), 9.0)?, q, axis, p))
        });
        let (_, q, axis, p) = level.min_by(|x, y| x.0.total_cmp(&y.0))?;
        let mut s = r.snap(p, base.n_at(p));
        let free = s.via.from.iter_mut().find(|x| x.is_none());
        free.into_iter().for_each(|x| *x = Some((q, axis)));
        Some(s)
    }
    /// On a locked line, whatever is under the pointer shows how far to go.
    fn on_locked_rail(&self, mut r: Rail, base: &Base) -> Snap {
        r.via.locked = true;
        let onto = |s: &Snap| {
            let mut on = r.snap(r.foot(&self.f, s.p), None);
            on.via.foot = Some(s.p).filter(|p| self.f.dist(*p, on.p) > EPS);
            on
        };
        if let Some(s) = &base.point {
            return onto(s);
        }
        if let Some(s) = self.on_rail(r, base) {
            return Snap { n: None, ..s };
        }
        let along = self.app.along_line(self.pos, r.o, r.d).map(|s| r.at(s));
        // Close to the line the pointer means the line itself.
        if let Some(p) = along
            && self.near(self.f.world(p), 9.0).is_some()
        {
            return r.snap(p, None);
        }
        if let Some(s) = &base.edge {
            return onto(s);
        }
        match (base.hit, along) {
            (Some(h), _) => r.snap(r.foot(&self.f, self.f.local(self.ray.at(h.t))), None),
            (None, p) => r.snap(p.unwrap_or(r.o), None),
        }
    }
    /// The foot of the anchor's perpendicular on the edge under the pointer.
    fn square_to_edge(&self) -> Option<Snap> {
        let a = self.ctx.anchor.filter(|_| self.ctx.axes && self.app.infer.relations())?;
        let from = self.f.world(a);
        self.edges.iter().filter(|e| e.d < 8.0).find_map(|e| {
            let ends = self.local(e);
            let [o, q] = ends.map(|p| self.f.world(p));
            let u = q - o;
            let t = (from - o).dot(u) / u.length_squared();
            let on = o + u * t;
            let ok = (0.0..=1.0).contains(&t) && on.distance(from) > EPS;
            if !ok || self.near(on, 8.0).is_none() || self.covered(on) || self.app.cut_away(on) {
                return None;
            }
            let p = ends[0] + (ends[1] - ends[0]) * t;
            let via = Via { owner: e.owner, edge: Some(ends), rail: Some((a, p - a)), ..Via::default() };
            Some(Snap { p, kind: Kind::Along(Rel::Perpendicular), n: None, via })
        })
    }
}

/// What lies under the pointer, before lines through the anchor come into play.
struct Base {
    hit: Option<Hit>,
    n: Option<DVec3>,
    /// Plane that an operation starting now would be on.
    surface: Option<Plane>,
    point: Option<Snap>,
    edge: Option<Snap>,
}

impl Base {
    fn new(q: &Probe) -> Self {
        let (app, f, m) = (q.app, &q.f, &q.app.doc.model);
        let hit = q.cast(&q.ray).filter(|_| app.look.style.face != FaceStyle::Wireframe);
        let n = hit.map(|h| match h.item {
            Item::Face(i) => m.face(i).map_or(DVec3::Z, |f| f.n),
            _ => f.local_normal(h.n),
        });
        let start = hit.zip(n).filter(|_| q.ctx.anchor.is_none());
        let surface = start.map(|(h, n)| Plane::new(f.local(q.ray.at(h.t)), n));
        let point = Self::arc_middle(q, app, f, Self::point(q, app, f));
        Self { hit, n, surface, point, edge: Self::edge(q) }
    }
    /// The surface's normal, unless something is about to start next to the surface.
    fn n_at(&self, p: DVec3) -> Option<DVec3> {
        self.n.filter(|_| self.surface.is_none_or(|s| s.contains(p)))
    }
    fn point(q: &Probe, app: &App, f: &Frame) -> Option<Snap> {
        let snap = |p, kind, owner, edge| Snap { p, kind, n: None, via: Via { owner, edge, ..Via::default() } };
        // Candidates are (screen distance, world, result).
        let closest_visible = |mut c: Vec<(f32, DVec3, Snap)>| {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.into_iter().take(8).find(|x| !q.covered(x.1)).map(|x| x.2)
        };
        let m = &app.doc.model;
        let own = app.scene.own_verts.iter().filter(|(v, w)| q.touches(*w, 0.0) && !q.ctx.skips_vert(*v));
        let own = own.filter_map(|(v, w)| Some((q.near(*w, 10.0)?, *w, snap(m.v(*v), Kind::End, None, None))));
        let marks = [(DVec3::ZERO, 10.0)].into_iter().chain(q.ctx.anchor.map(|a| (a, 6.0)));
        let marks = marks.filter_map(|(p, r)| Some((q.near(f.world(p), r)?, f.world(p), snap(p, Kind::End, None, None))));
        let around = app.scene.verts.iter().chain(&app.rest.verts).filter(|v| q.touches(v.1, 0.0) && !q.ctx.skips(app, v.0));
        let around = around.filter_map(|v| Some((q.near(v.1, 10.0)?, v.1, snap(f.local(v.1), Kind::End, Some(v.0), None))));
        if let Some(s) = closest_visible(own.chain(marks).chain(around).collect()) {
            return Some(s);
        }
        let on: Vec<&Near> = q.edges.iter().filter(|e| e.d < 8.0).take(12).collect();
        let mut cross = vec![];
        for (i, e) in on.iter().enumerate() {
            let owner = e.owner;
            for g in &on[..i] {
                let Some((s, t)) = segment_cross(e.a, e.b, g.a, g.b) else { continue };
                let p = e.a + (e.b - e.a) * s;
                let both = [s, t].iter().all(|x| (0.0..=1.0).contains(x)) && p.distance(g.a + (g.b - g.a) * t) < EPS;
                if both && let Some(d) = q.near(p, 9.0) {
                    cross.push((d, p, snap(f.local(p), Kind::Cross, owner.and(g.owner), None)));
                }
            }
            if i < 4 {
                let (len, dir) = (e.a.distance(e.b), (e.b - e.a).normalize_or_zero());
                let faces = q.pierced(e.a, dir, 9.0).filter(|x| (0.0..=len).contains(&(x.1 - e.a).dot(dir)));
                cross.extend(faces.map(|(d, p)| (d, p, snap(f.local(p), Kind::Cross, owner, None))));
            }
        }
        if let Some(s) = closest_visible(cross) {
            return Some(s);
        }
        let mids = on.iter().filter(|e| e.guide.is_none()).filter_map(|e| {
            // Of an edge that is cut off only a part is there, whose middle means nothing.
            let cut = |p: DVec3| app.rest.cut_by.iter().any(|pl| pl.contains(p));
            if e.owner.is_some() && (cut(e.a) || cut(e.b)) {
                return None;
            }
            let [a, b] = q.local(e);
            let w = f.world((a + b) * 0.5);
            if e.owner.is_none() && app.cut_away(w) {
                return None;
            }
            Some((q.near(w, 8.0)?, w, snap((a + b) * 0.5, Kind::Mid, e.owner, Some([a, b]))))
        });
        if let Some(s) = closest_visible(mids.collect()) {
            return Some(s);
        }
        let centres = app.infer.rims.iter().filter_map(|r| Some((q.near(r.centre, 10.0)?, r.centre)));
        let (_, c) = centres.min_by(|x, y| x.0.total_cmp(&y.0))?;
        Some(snap(f.local(c), Kind::Center, None, None))
    }
    /// The middle of the arc under the pointer, where that is at least as close as what was found.
    /// It is a corner or the middle of a segment of it as a rule, but means more.
    fn arc_middle(q: &Probe, app: &App, f: &Frame, found: Option<Snap>) -> Option<Snap> {
        let e = q.edges.iter().filter(|e| e.d < 10.0).take(8).find(|e| e.curve && e.guide.is_none());
        let middle = e.and_then(|e| Some((e.owner, app.rim_through([e.a, e.b])?.middle()?)));
        let Some((owner, p)) = middle else { return found };
        let on = q.near(p, 10.0).filter(|_| !q.covered(p));
        let Some(d) = on else { return found };
        match found {
            Some(s) if q.near(f.world(s.p), 100.0).is_some_and(|x| x < d - 0.5) => found,
            // As exact as what is there.
            Some(s) if f.world(s.p).distance(p) < EPS => Some(Snap { kind: Kind::ArcMid, ..s }),
            _ => Some(Snap { p: f.local(p), kind: Kind::ArcMid, n: None, via: Via { owner, ..Via::default() } }),
        }
    }
    fn edge(q: &Probe) -> Option<Snap> {
        let e = q.edges.iter().filter(|e| e.d < 8.0).take(8).find(|e| !q.covered(e.at))?;
        let via = Via { owner: e.owner, edge: Some(q.local(e)), guide: e.guide, ..Via::default() };
        Some(Snap { p: q.f.local(e.at), kind: Kind::Edge, n: None, via })
    }
}

/// Point of a segment closest to `p`.
pub fn closest(p: Pos2, a: Pos2, b: Pos2) -> Pos2 {
    let d = b - a;
    let t = if d.length_sq() > 0.0 { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    a + d * t
}

/// The part of a segment inside a rectangle (Liang–Barsky).
pub fn clip(r: Rect, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
    let (mut t0, mut t1, d) = (0.0f32, 1.0f32, b - a);
    for (p, q) in [(-d.x, a.x - r.left()), (d.x, r.right() - a.x), (-d.y, a.y - r.top()), (d.y, r.bottom() - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 <= t1).then(|| [a + d * t0, a + d * t1])
}
