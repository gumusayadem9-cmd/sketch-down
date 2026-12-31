//! Application state, tools and user interface.

use crate::{
    camera::Camera,
    export,
    geom::{Basis, EPS, Plane, Ray, segment_cross},
    icons,
    model::Model,
    render::{Item, Renderer, Scene, View},
    units::Unit,
};
use eframe::egui::{self, Color32, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, vec2};
use eframe::{egui_glow, glow};
use glam::DVec3;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Line,
    Rect,
    Circle,
    PushPull,
    Move,
    Erase,
    Paint,
    Measure,
    Orbit,
    Pan,
}

/// tool, Turkish name, English name, shortcut
const TOOLS: [(Tool, &str, &str, Key); 11] = [
    (Tool::Select, "Seç", "Select", Key::Space),
    (Tool::Line, "Çizgi", "Line", Key::L),
    (Tool::Rect, "Dikdörtgen", "Rectangle", Key::R),
    (Tool::Circle, "Daire", "Circle", Key::C),
    (Tool::PushPull, "İt/Çek", "Push/Pull", Key::P),
    (Tool::Move, "Taşı", "Move", Key::M),
    (Tool::Erase, "Silgi", "Eraser", Key::E),
    (Tool::Paint, "Boya", "Paint", Key::B),
    (Tool::Measure, "Ölç", "Measure", Key::T),
    (Tool::Orbit, "Döndür", "Orbit", Key::O),
    (Tool::Pan, "Kaydır", "Pan", Key::H),
];

const PALETTE: [[u8; 3]; 16] = [
    [245, 245, 240], [201, 203, 207], [122, 126, 133], [52, 55, 61],
    [196, 87, 65], [224, 137, 62], [240, 196, 83], [150, 176, 84],
    [71, 133, 90], [84, 163, 168], [83, 137, 196], [60, 80, 140],
    [139, 94, 60], [193, 154, 107], [222, 196, 160], [168, 110, 150],
];
const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];
const AXIS_COLORS: [Color32; 3] =
    [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 150, 70), Color32::from_rgb(40, 90, 220)];
const PREVIEW: Color32 = Color32::from_rgb(30, 32, 38);
const UNDO_BYTES: usize = 256 << 20;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    End,
    Mid,
    Edge,
    Face,
    Axis(usize),
    Free,
}

#[derive(Clone, Copy, Debug)]
struct Snap {
    p: DVec3,
    kind: Kind,
    face: Option<u32>,
}

/// An operation in progress between its first and last click.
enum Op {
    /// Line, rectangle, circle, tape.
    Draw { from: DVec3, n: DVec3 },
    Push { base: Model, face: u32, from: DVec3, n: DVec3, d: f64 },
    Move { base: Model, ids: HashSet<u32>, from: DVec3, d: DVec3 },
    /// Selection rectangle.
    Band { from: Pos2 },
    Erase { base: Model },
}

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    New,
    Open,
    Quit,
}

pub struct App {
    model: Model,
    undo: Vec<Model>,
    redo: Vec<Model>,
    sel: HashSet<Item>,
    tool: Tool,
    op: Option<Op>,
    lock: Option<usize>,
    typed: String,
    press: Pos2,
    pivot: DVec3,
    last_push: f64,
    sides: usize,
    color: Option<[u8; 3]>,
    measured: Option<(DVec3, DVec3)>,

    camera: Camera,
    rect: Rect,
    scene: Arc<Scene>,
    rev: u64,
    stale: bool,
    renderer: Arc<Mutex<Renderer>>,

    path: Option<PathBuf>,
    dirty: bool,
    pending: Option<Pending>,
    quitting: bool,
    note: String,
    title: String,
    turkish: bool,
    unit: Unit,
    grid: bool,
    help: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Result<Self, String> {
        let gl = cc.gl.as_ref().ok_or("OpenGL is not available")?;
        cc.egui_ctx.set_theme(egui::Theme::Light);
        let mut app = Self {
            model: Model::default(),
            undo: vec![],
            redo: vec![],
            sel: HashSet::new(),
            tool: Tool::Rect,
            op: None,
            lock: None,
            typed: String::new(),
            press: Pos2::ZERO,
            pivot: DVec3::ZERO,
            last_push: 0.0,
            sides: 24,
            color: Some(PALETTE[4]),
            measured: None,
            camera: Camera::default(),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)),
            scene: Arc::default(),
            rev: 0,
            stale: true,
            renderer: Arc::new(Mutex::new(Renderer::new(gl)?)),
            path: None,
            dirty: false,
            pending: None,
            quitting: false,
            note: String::new(),
            title: String::new(),
            turkish: true,
            unit: Unit::M,
            grid: true,
            help: false,
        };
        if let Some(p) = path {
            app.load(p);
        }
        Ok(app)
    }

    fn t(&self, tr: &'static str, en: &'static str) -> &'static str {
        if self.turkish { tr } else { en }
    }

    // ---- history ----------------------------------------------------------

    fn commit(&mut self, before: Model) {
        self.undo.push(before);
        self.redo.clear();
        let mut total = 0;
        let keep = self.undo.iter().rev().take_while(|m| {
            total += m.bytes();
            total <= UNDO_BYTES
        });
        let drop = self.undo.len() - keep.count().max(1);
        self.undo.drain(..drop);
        self.dirty = true;
        self.touch();
    }
    fn touch(&mut self) {
        let m = &self.model;
        self.sel.retain(|i| match i {
            Item::Edge(e) => m.edge(*e).is_some(),
            Item::Face(f) => m.face(*f).is_some(),
        });
        self.stale = true;
    }
    fn edit(&mut self, f: impl FnOnce(&mut Model)) {
        let before = self.model.clone();
        f(&mut self.model);
        self.commit(before);
    }
    fn step(&mut self, back: bool) {
        self.cancel();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(m) = from.pop() {
            to.push(std::mem::replace(&mut self.model, m));
            self.sel.clear();
            self.dirty = true;
            self.touch();
        }
    }
    fn cancel(&mut self) {
        if let Some(Op::Push { base, .. } | Op::Move { base, .. } | Op::Erase { base }) = self.op.take() {
            self.model = base;
            self.touch();
        }
        self.typed.clear();
        self.lock = None;
        self.measured = None;
    }
    fn set_tool(&mut self, t: Tool) {
        if t != self.tool {
            self.cancel();
            self.tool = t;
            self.note.clear();
        }
    }

    // ---- files --------------------------------------------------------------

    fn load(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Model::from_json(&s)) {
            Ok(m) => {
                self.reset(m);
                self.path = Some(p);
                self.fit();
            }
            Err(e) => self.note = format!("{}: {e}", self.t("Açılamadı", "Could not open")),
        }
    }
    fn reset(&mut self, m: Model) {
        self.cancel();
        self.model = m;
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.path = None;
        self.dirty = false;
        self.touch();
    }
    fn save(&mut self, ask: bool) -> bool {
        // Never write a half-finished preview.
        self.cancel();
        let path = if ask { None } else { self.path.clone() };
        let path = path.or_else(|| {
            rfd::FileDialog::new().add_filter("sketch-down", &["skd"]).set_file_name("model.skd").save_file()
        });
        let Some(path) = path else { return false };
        // Write next to the target first, so a failure cannot destroy the old file.
        let tmp = path.with_extension("skd.tmp");
        let res = serde_json::to_string(&self.model)
            .map_err(std::io::Error::other)
            .and_then(|s| std::fs::write(&tmp, s))
            .and_then(|()| std::fs::rename(&tmp, &path));
        match res {
            Ok(()) => {
                self.note = format!("{}: {}", self.t("Kaydedildi", "Saved"), path.display());
                self.path = Some(path);
                self.dirty = false;
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("Kaydedilemedi", "Could not save"));
                false
            }
        }
    }
    fn export(&mut self, ext: &'static str) {
        self.cancel();
        let name = format!("model.{ext}");
        let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() else { return };
        let res = if ext == "stl" {
            std::fs::write(&p, export::stl(&self.model))
        } else {
            let mtl = p.with_extension("mtl");
            let name = mtl.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (o, m) = export::obj(&self.model, &name);
            std::fs::write(&p, o).and_then(|()| std::fs::write(mtl, m))
        };
        self.note = match res {
            Ok(()) => format!("{}: {}", self.t("Dışa aktarıldı", "Exported"), p.display()),
            Err(e) => format!("{}: {e}", self.t("Dışa aktarılamadı", "Could not export")),
        };
    }
    fn request(&mut self, p: Pending, ctx: &egui::Context) {
        if self.dirty { self.pending = Some(p) } else { self.perform(p, ctx) }
    }
    fn perform(&mut self, p: Pending, ctx: &egui::Context) {
        self.pending = None;
        match p {
            Pending::New => self.reset(Model::default()),
            Pending::Open => {
                if let Some(p) = rfd::FileDialog::new().add_filter("sketch-down", &["skd"]).pick_file() {
                    self.load(p);
                }
            }
            Pending::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // ---- picking and inference ------------------------------------------------

    fn fit(&mut self) {
        match self.model.bounds() {
            Some((a, b)) => self.camera.fit(a, b),
            None => self.camera = Camera::default(),
        }
    }
    fn view(&mut self, yaw: f64, pitch: f64) {
        (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
        self.fit();
        if self.model.is_empty() {
            (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
            self.camera.fit(DVec3::splat(-2.0), DVec3::splat(3.0));
        }
    }
    fn hidden(&self, p: DVec3, skip: &impl Fn(u32) -> bool) -> bool {
        let v = p - self.camera.eye;
        let len = v.length();
        let hit = self.scene.raycast(&Ray { o: self.camera.eye, d: v / len }, skip);
        hit.is_some_and(|(t, _)| t < len * (1.0 - 1e-4) - 1e-4)
    }

    fn snap(&self, pos: Pos2) -> Snap {
        let none = HashSet::new();
        let (anchor, moving) = match &self.op {
            Some(Op::Draw { from, .. }) => (Some(*from), &none),
            Some(Op::Move { from, ids, .. }) => (Some(*from), ids),
            _ => (None, &none),
        };
        // Geometry being dragged must not attract the pointer.
        let m = &self.model;
        let skip = |f: u32| {
            !moving.is_empty()
                && m.face(f).is_none_or(|f| f.loops.iter().flatten().any(|v| moving.contains(v)))
        };
        let free = self.snap_free(pos, anchor, moving, &skip);
        let (Some(a), Some(i)) = (anchor, self.lock) else { return free };
        let shape = matches!(self.tool, Tool::Rect | Tool::Circle);
        if shape {
            return free;
        }
        if let Some(p) = self.axis_meets_edge(pos, a, i, moving) {
            return Snap { p, kind: Kind::Axis(i), face: None };
        }
        let s = match free.kind {
            Kind::Free | Kind::Axis(_) => {
                self.camera.ray(pos, self.rect).closest_on_line(a, AXES[i]).unwrap_or(0.0)
            }
            _ => (free.p - a).dot(AXES[i]),
        };
        Snap { p: a + AXES[i] * s, kind: Kind::Axis(i), face: None }
    }

    /// Where the axis through `a` crosses an edge near the pointer, so lines end exactly on it.
    fn axis_meets_edge(&self, pos: Pos2, a: DVec3, axis: usize, moving: &HashSet<u32>) -> Option<DVec3> {
        let m = &self.model;
        m.edges()
            .filter(|(_, e)| !e.soft && !moving.contains(&e.a) && !moving.contains(&e.b))
            .filter_map(|(_, e)| {
                let (p, q) = (m.v(e.a), m.v(e.b));
                let [x, y] = self.camera.project_seg(p, q, self.rect)?;
                if seg_dist(pos, x, y) > 12.0 {
                    return None;
                }
                let (s, t) = segment_cross(a, a + AXES[axis], p, q)?;
                let (c, on) = (a + AXES[axis] * s, p + (q - p) * t);
                let hits = (-1e-9..=1.0 + 1e-9).contains(&t) && c.distance(on) < EPS && s.abs() > EPS;
                let d = self.camera.project(on, self.rect)?.distance(pos);
                (hits && d < 12.0).then_some((d, on))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|x| x.1)
    }

    fn snap_free(&self, pos: Pos2, anchor: Option<DVec3>, moving: &HashSet<u32>, skip: &impl Fn(u32) -> bool) -> Snap {
        let (cam, rect, m) = (&self.camera, self.rect, &self.model);
        let ray = cam.ray(pos, rect);
        let near = |p: DVec3, r: f32| cam.project(p, rect).map(|q| q.distance(pos)).filter(|d| *d < r);
        let closest_visible = |mut c: Vec<(f32, DVec3)>| {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.into_iter().take(8).find(|(_, p)| !self.hidden(*p, skip)).map(|x| x.1)
        };
        let hit = self.scene.raycast(&ray, skip);
        let face = hit.map(|h| h.1);

        let mut ends: Vec<(f32, DVec3)> =
            m.verts().filter(|(i, _)| !moving.contains(i)).filter_map(|(_, p)| Some((near(p, 10.0)?, p))).collect();
        ends.extend(near(DVec3::ZERO, 10.0).map(|d| (d, DVec3::ZERO)));
        ends.extend(anchor.and_then(|a| Some((near(a, 6.0)?, a))));
        if let Some(p) = closest_visible(ends) {
            return Snap { p, kind: Kind::End, face };
        }
        let (mut mids, mut on) = (vec![], vec![]);
        for (_, e) in m.edges() {
            if e.soft || moving.contains(&e.a) || moving.contains(&e.b) {
                continue;
            }
            let (a, b) = (m.v(e.a), m.v(e.b));
            let Some([p, q]) = cam.project_seg(a, b, rect) else { continue };
            let d = seg_dist(pos, p, q);
            if d > 8.0 {
                continue;
            }
            let c = (a + b) * 0.5;
            if !e.curve && let Some(d) = near(c, 8.0) {
                mids.push((d, c));
            }
            let len = a.distance(b);
            if let Some(s) = ray.closest_on_line(a, (b - a) / len) {
                on.push((d, a + (b - a) / len * s.clamp(0.0, len)));
            }
        }
        if let Some(p) = closest_visible(mids) {
            return Snap { p, kind: Kind::Mid, face };
        }
        let on = closest_visible(on);
        // Axis inference; an edge crossing the axis line is still respected.
        if let Some(a) = anchor
            && self.lock.is_none()
            && !matches!(self.tool, Tool::Rect | Tool::Circle)
        {
            let best = (0..3)
                .filter_map(|i| {
                    let p = a + AXES[i] * ray.closest_on_line(a, AXES[i])?;
                    Some((near(p, 9.0)?, i, p))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((_, i, p)) = best {
                let p = self.axis_meets_edge(pos, a, i, moving).unwrap_or(p);
                return Snap { p, kind: Kind::Axis(i), face };
            }
        }
        if let Some(p) = on {
            return Snap { p, kind: Kind::Edge, face };
        }
        if let Some((t, f)) = hit {
            return Snap { p: ray.at(t), kind: Kind::Face, face: Some(f) };
        }
        let p = self.empty_space(&ray, anchor.unwrap_or(DVec3::ZERO));
        Snap { p, kind: Kind::Free, face: None }
    }

    /// The ground plane, or a plane facing the camera when looking at the sky.
    fn empty_space(&self, ray: &Ray, near: DVec3) -> DVec3 {
        let reach = 50.0 * (1.0 + self.camera.eye.distance(near));
        let ground = Plane { n: DVec3::Z, d: 0.0 };
        let facing = Plane::new(near, self.camera.forward());
        [ground, facing]
            .iter()
            .find_map(|p| ray.plane(p).filter(|t| *t > 0.0 && *t < reach))
            .map_or(near, |t| ray.at(t))
    }

    fn edge_at(&self, pos: Pos2) -> Option<u32> {
        let ray = self.camera.ray(pos, self.rect);
        let mut c: Vec<(f32, u32, DVec3)> = self
            .model
            .edges()
            .filter(|(_, e)| !e.soft)
            .filter_map(|(i, e)| {
                let (a, b) = (self.model.v(e.a), self.model.v(e.b));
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
    fn face_at(&self, pos: Pos2) -> Option<u32> {
        self.scene.raycast(&self.camera.ray(pos, self.rect), |_| false).map(|x| x.1)
    }
    fn item_at(&self, pos: Pos2) -> Option<Item> {
        self.edge_at(pos).map(Item::Edge).or_else(|| self.face_at(pos).map(Item::Face))
    }
    /// Point the camera moves around.
    fn focus(&self, pos: Pos2) -> DVec3 {
        let ray = self.camera.ray(pos, self.rect);
        if let Some((t, _)) = self.scene.raycast(&ray, |_| false) {
            return ray.at(t);
        }
        let c = self.model.bounds().map_or(DVec3::ZERO, |(a, b)| (a + b) * 0.5);
        self.empty_space(&ray, c)
    }

    fn item_verts(&self, items: &HashSet<Item>) -> HashSet<u32> {
        let mut v = HashSet::new();
        for i in items {
            match *i {
                Item::Edge(e) => v.extend(self.model.edge(e).map(|e| [e.a, e.b]).into_iter().flatten()),
                Item::Face(f) => v.extend(self.model.face(f).into_iter().flat_map(|f| f.loops.iter().flatten())),
            }
        }
        v
    }

    // ---- tool geometry ----------------------------------------------------------

    fn draw_plane(&self, n: DVec3) -> DVec3 {
        self.lock.map_or(n, |i| AXES[i])
    }
    /// Second corner / rim point: the snap brought into the drawing plane.
    fn in_plane(&self, pos: Pos2, s: &Snap, from: DVec3, n: DVec3) -> DVec3 {
        let pl = Plane::new(from, n);
        let snapped = matches!(s.kind, Kind::End | Kind::Mid | Kind::Edge);
        let ray = self.camera.ray(pos, self.rect);
        match ray.plane(&pl).filter(|t| *t > 0.0 && *t < 1e4) {
            Some(t) if !snapped => ray.at(t),
            _ => s.p - pl.n * pl.dist(s.p),
        }
    }
    fn rect_pts(from: DVec3, n: DVec3, w: f64, h: f64) -> Vec<DVec3> {
        let b = Basis::new(from, n);
        vec![from, from + b.u * w, from + b.u * w + b.v * h, from + b.v * h]
    }
    fn circle_pts(&self, c: DVec3, n: DVec3, rim: DVec3) -> Vec<DVec3> {
        let (x, k) = (rim - c, self.sides);
        let y = n.normalize().cross(x);
        (0..k)
            .map(|i| {
                let (s, co) = (i as f64 / k as f64 * std::f64::consts::TAU).sin_cos();
                c + x * co + y * s
            })
            .collect()
    }
    fn outline(&self, from: DVec3, n: DVec3, to: DVec3) -> Vec<DVec3> {
        if self.tool == Tool::Circle {
            return self.circle_pts(from, n, to);
        }
        let (b, d) = (Basis::new(from, n), to - from);
        Self::rect_pts(from, n, d.dot(b.u), d.dot(b.v))
    }
    fn finish_shape(&mut self, pts: Vec<DVec3>, curve: bool) {
        self.op = None;
        self.lock = None;
        let area = crate::geom::newell(&pts).length();
        if area < 1e-8 {
            return;
        }
        let segs: Vec<_> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
        self.edit(|m| m.draw(&segs, curve));
    }
    fn finish_line(&mut self, a: DVec3, b: DVec3) {
        if a.distance(b) < 1e-4 {
            return;
        }
        let before = self.model.faces().count();
        self.edit(|m| m.draw(&[(a, b)], false));
        self.lock = None;
        // Closing a face ends the chain, as in SketchUp.
        let closed = self.model.faces().count() != before;
        self.op = (!closed).then_some(Op::Draw { from: b, n: DVec3::Z });
    }

    fn set_push(&mut self, dist: f64) {
        if let Some(Op::Push { base, face, d, .. }) = &mut self.op
            && (dist - *d).abs() > 1e-9
        {
            *d = dist;
            self.model = base.clone();
            self.model.push_pull(*face, dist);
            self.stale = true;
        }
    }
    fn set_move(&mut self, delta: DVec3) {
        if let Some(Op::Move { base, ids, d, .. }) = &mut self.op
            && delta.distance(*d) > 1e-9
        {
            *d = delta;
            self.model = base.clone();
            self.model.translate(ids, delta);
            self.stale = true;
        }
    }
    /// Accepts the live preview of push/pull or move.
    fn finish_live(&mut self) {
        match self.op.take() {
            Some(Op::Push { base, d, .. }) if d.abs() > 1e-6 => {
                self.last_push = d;
                self.sel.clear();
                self.commit(base);
            }
            Some(Op::Move { base, d, .. }) if d.length() > 1e-6 => {
                if base.edges().count() != self.model.edges().count() {
                    self.sel.clear();
                }
                self.commit(base);
            }
            Some(Op::Push { base, .. } | Op::Move { base, .. }) => {
                self.model = base;
                self.touch();
            }
            _ => {}
        }
        self.lock = None;
    }

    /// Updates the live operation for the current pointer position.
    fn hover(&mut self, pos: Pos2, s: &Snap) {
        match &self.op {
            Some(Op::Push { base, from, n, .. }) => {
                let (from, n) = (*from, *n);
                // Heights of other corners are available as references, except the face's own.
                let level = base
                    .verts()
                    .filter(|(_, p)| (*p - from).dot(n).abs() > 1e-6)
                    .filter_map(|(_, p)| {
                        let d = self.camera.project(p, self.rect)?.distance(pos);
                        (d < 9.0).then_some((d, (p - from).dot(n)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|x| x.1);
                if let Some(d) = level.or_else(|| self.camera.ray(pos, self.rect).closest_on_line(from, n)) {
                    self.set_push(d.clamp(-1e4, 1e4));
                }
            }
            Some(Op::Move { from, .. }) => {
                let d = s.p - *from;
                self.set_move(d);
            }
            _ => {}
        }
    }

    fn click(&mut self, pos: Pos2, s: Snap) {
        self.typed.clear();
        self.note.clear();
        match self.tool {
            Tool::Line => match self.op {
                Some(Op::Draw { from, .. }) => self.finish_line(from, s.p),
                _ => self.op = Some(Op::Draw { from: s.p, n: DVec3::Z }),
            },
            Tool::Measure => match self.op.take() {
                Some(Op::Draw { from, .. }) => self.measured = Some((from, s.p)),
                _ => {
                    self.measured = None;
                    self.op = Some(Op::Draw { from: s.p, n: DVec3::Z });
                }
            },
            Tool::Rect | Tool::Circle => match self.op {
                Some(Op::Draw { from, n }) => {
                    let n = self.draw_plane(n);
                    let pts = self.outline(from, n, self.in_plane(pos, &s, from, n));
                    self.finish_shape(pts, self.tool == Tool::Circle);
                }
                _ => {
                    let n = s.face.and_then(|f| self.model.face(f)).map_or(DVec3::Z, |f| f.n);
                    self.op = Some(Op::Draw { from: s.p, n });
                }
            },
            Tool::PushPull => {
                if self.op.is_some() {
                    self.finish_live();
                } else if let Some(face) = self.face_at(pos) {
                    let f = self.model.face(face).unwrap();
                    let from = self
                        .camera
                        .ray(pos, self.rect)
                        .plane(&self.model.plane(f))
                        .map_or(s.p, |t| self.camera.ray(pos, self.rect).at(t));
                    self.op = Some(Op::Push { base: self.model.clone(), face, from, n: f.n, d: 0.0 });
                }
            }
            Tool::Move => {
                if self.op.is_some() {
                    self.finish_live();
                    return;
                }
                let mut ids = self.item_verts(&self.sel);
                if ids.is_empty() {
                    let corner = (s.kind == Kind::End)
                        .then(|| self.model.verts().find(|(_, p)| p.distance(s.p) < 1e-6).map(|x| x.0))
                        .flatten();
                    ids = match corner {
                        Some(v) => HashSet::from([v]),
                        None => self.item_verts(&self.item_at(pos).into_iter().collect()),
                    };
                }
                if !ids.is_empty() {
                    self.op = Some(Op::Move { base: self.model.clone(), ids, from: s.p, d: DVec3::ZERO });
                }
            }
            Tool::Paint => {
                if let Some(f) = self.face_at(pos) {
                    let c = self.color;
                    let targets: Vec<u32> = if self.sel.contains(&Item::Face(f)) {
                        self.sel.iter().filter_map(|i| if let Item::Face(f) = i { Some(*f) } else { None }).collect()
                    } else {
                        vec![f]
                    };
                    self.edit(|m| targets.iter().for_each(|&f| m.paint(f, c)));
                }
            }
            Tool::Erase => {
                self.op = Some(Op::Erase { base: self.model.clone() });
                self.rub(pos);
            }
            Tool::Select => self.op = Some(Op::Band { from: pos }),
            Tool::Orbit | Tool::Pan => {}
        }
    }
    fn rub(&mut self, pos: Pos2) {
        if let Some(e) = self.edge_at(pos) {
            self.model.erase_edges(&HashSet::from([e]));
            self.touch();
            // Picking must see the change immediately.
            self.rebuild();
        }
    }
    fn release(&mut self, pos: Pos2, s: Snap, mods: Modifiers, clicks: u32) {
        let dragged = pos.distance(self.press) > 6.0;
        match &self.op {
            Some(Op::Band { from }) => {
                let from = *from;
                self.op = None;
                if dragged { self.band_select(from, pos, mods) } else { self.click_select(pos, mods, clicks) }
            }
            Some(Op::Erase { .. }) => {
                if let Some(Op::Erase { base }) = self.op.take()
                    && base.edges().count() != self.model.edges().count()
                {
                    self.commit(base);
                }
            }
            Some(_) if dragged => self.click(pos, s),
            _ => {}
        }
        // A second quick click on a face repeats the last distance.
        if self.tool == Tool::PushPull && clicks == 2 && !dragged && self.last_push != 0.0 {
            self.cancel();
            self.rebuild();
            if let Some(f) = self.face_at(pos) {
                let d = self.last_push;
                self.edit(|m| {
                    m.push_pull(f, d);
                });
            }
        }
    }
    fn click_select(&mut self, pos: Pos2, mods: Modifiers, clicks: u32) {
        let extend = mods.shift || mods.command;
        let hit = self.item_at(pos);
        if clicks >= 2 {
            if let Some(i) = hit {
                self.sel.insert(i);
                if clicks == 2 {
                    match i {
                        Item::Face(f) => self.sel.extend(self.model.edges_of_face(f).into_iter().map(Item::Edge)),
                        Item::Edge(e) => {
                            self.sel.extend(self.model.edge_faces().remove(&e).unwrap_or_default().into_iter().map(Item::Face))
                        }
                    }
                } else {
                    self.select_connected();
                }
            }
        } else {
            if !extend {
                self.sel.clear();
            }
            if let Some(i) = hit
                && !(extend && self.sel.remove(&i))
            {
                self.sel.insert(i);
            }
        }
        self.stale = true;
    }
    fn select_connected(&mut self) {
        let v = self.model.connected(&self.item_verts(&self.sel));
        self.sel.extend(self.model.edges().filter(|(_, e)| v.contains(&e.a)).map(|(i, _)| Item::Edge(i)));
        self.sel.extend(self.model.faces().filter(|(_, f)| v.contains(&f.loops[0][0])).map(|(i, _)| Item::Face(i)));
        self.stale = true;
    }
    fn select_all(&mut self) {
        self.sel = self.model.edges().map(|x| Item::Edge(x.0)).chain(self.model.faces().map(|x| Item::Face(x.0))).collect();
        self.stale = true;
    }
    /// Left to right selects what is enclosed, right to left what is touched.
    fn band_select(&mut self, a: Pos2, b: Pos2, mods: Modifiers) {
        let r = Rect::from_two_pos(a, b);
        let window = b.x > a.x;
        if !(mods.shift || mods.command) {
            self.sel.clear();
        }
        let hit = |i: u32| {
            let e = self.model.edge(i).unwrap();
            let s = self.camera.project_seg(self.model.v(e.a), self.model.v(e.b), self.rect);
            s.is_some_and(|[p, q]| if window { r.contains(p) && r.contains(q) } else { touches(r, p, q) })
        };
        let edges: HashSet<u32> = self.model.edges().map(|x| x.0).filter(|&i| hit(i)).collect();
        let faces: Vec<u32> = self
            .model
            .faces()
            .map(|x| x.0)
            .filter(|&f| {
                let mut es = self.model.edges_of_face(f).into_iter();
                if window { es.all(|e| edges.contains(&e)) } else { es.any(|e| edges.contains(&e)) }
            })
            .collect();
        self.sel.extend(edges.into_iter().map(Item::Edge));
        self.sel.extend(faces.into_iter().map(Item::Face));
        self.stale = true;
    }
    fn delete(&mut self) {
        self.cancel();
        let sel = std::mem::take(&mut self.sel);
        if sel.is_empty() {
            return;
        }
        self.edit(|m| {
            m.erase_faces(sel.iter().filter_map(|i| if let Item::Face(f) = i { Some(*f) } else { None }));
            m.erase_edges(&sel.iter().filter_map(|i| if let Item::Edge(e) = i { Some(*e) } else { None }).collect());
        });
        self.sel.clear();
    }
    fn reverse(&mut self) {
        let fs: Vec<u32> = self.sel.iter().filter_map(|i| if let Item::Face(f) = i { Some(*f) } else { None }).collect();
        if !fs.is_empty() {
            self.edit(|m| fs.iter().for_each(|&f| m.reverse(f)));
        }
    }

    /// Applies the measurement typed by the user.
    fn enter(&mut self, pos: Pos2, s: &Snap) {
        let text = std::mem::take(&mut self.typed);
        let len = self.unit.parse(&text);
        let done = match &self.op {
            Some(Op::Draw { from, n }) => {
                let (from, n) = (*from, self.draw_plane(*n));
                match self.tool {
                    Tool::Line => len.zip((s.p - from).try_normalize()).map(|(l, d)| self.finish_line(from, from + d * l)),
                    Tool::Rect => self.unit.parse_pair(&text).map(|(w, h)| {
                        let (b, d) = (Basis::new(from, n), self.in_plane(pos, s, from, n) - from);
                        let sign = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
                        let pts = Self::rect_pts(from, n, w * sign(d.dot(b.u)), h * sign(d.dot(b.v)));
                        self.finish_shape(pts, false)
                    }),
                    Tool::Circle => self.set_sides(&text).or_else(|| {
                        let d = (self.in_plane(pos, s, from, n) - from).try_normalize().unwrap_or(Basis::new(from, n).u);
                        len.filter(|l| *l > 0.0).map(|r| {
                            let pts = self.circle_pts(from, n, from + d * r);
                            self.finish_shape(pts, true)
                        })
                    }),
                    _ => None,
                }
            }
            Some(Op::Push { d, .. }) => {
                let sign = if *d < 0.0 { -1.0 } else { 1.0 };
                len.map(|l| {
                    self.set_push(l * sign);
                    self.finish_live();
                })
            }
            Some(Op::Move { d, .. }) => len.zip(d.try_normalize()).map(|(l, d)| {
                self.set_move(d * l);
                self.finish_live();
            }),
            _ => (self.tool == Tool::Circle).then(|| self.set_sides(&text)).flatten(),
        };
        if done.is_none() {
            self.note = format!("{}: {text}", self.t("Geçersiz ölçü", "Invalid measurement"));
        }
    }
    /// `36s` changes the number of circle segments.
    fn set_sides(&mut self, text: &str) -> Option<()> {
        let k: usize = text.trim().strip_suffix('s')?.trim().parse().ok()?;
        (3..=360).contains(&k).then(|| self.sides = k)
    }

    // ---- input -----------------------------------------------------------------

    fn keys(&mut self, ctx: &egui::Context, pos: Pos2, s: &Snap) {
        let cmd = Modifiers::COMMAND;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(cmd | Modifiers::SHIFT, Key::Z) || hit(cmd, Key::Y) {
            self.step(false);
        } else if hit(cmd, Key::Z) {
            self.step(true);
        }
        if hit(cmd | Modifiers::SHIFT, Key::S) {
            self.save(true);
        } else if hit(cmd, Key::S) {
            self.save(false);
        }
        if hit(cmd, Key::N) {
            self.request(Pending::New, ctx);
        }
        if hit(cmd, Key::O) {
            self.request(Pending::Open, ctx);
        }
        if hit(cmd, Key::A) {
            self.set_tool(Tool::Select);
            self.select_all();
        }
        if hit(Modifiers::NONE, Key::Escape) {
            if self.op.is_none() && !self.sel.is_empty() {
                self.sel.clear();
                self.stale = true;
            }
            self.cancel();
        }
        if hit(Modifiers::NONE, Key::Delete) {
            self.delete();
        }
        if hit(Modifiers::NONE, Key::Backspace) && self.typed.pop().is_none() {
            self.delete();
        }
        for (k, i) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 1), (Key::ArrowUp, 2)] {
            if hit(Modifiers::NONE, k) {
                self.lock = if self.lock == Some(i) { None } else { Some(i) };
            }
        }
        if hit(Modifiers::NONE, Key::ArrowDown) {
            self.lock = None;
        }
        if hit(Modifiers::NONE, Key::Enter) && !self.typed.is_empty() {
            self.enter(pos, s);
        }
        // Digits start a measurement; until then letters are shortcuts.
        let text: String = ctx.input(|i| {
            if i.modifiers.command {
                return String::new();
            }
            i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()
        });
        for c in text.chars().flat_map(char::to_lowercase) {
            if c.is_ascii_digit() || (self.typed.is_empty() && matches!(c, '.' | '-')) {
                self.typed.push(c);
            } else if !self.typed.is_empty() {
                if ".,;x*mcs".contains(c) && self.typed.len() < 32 {
                    self.typed.push(c);
                }
            } else if c == 'z' {
                self.fit();
            } else if let Some(t) =
                TOOLS.iter().find(|t| t.3 == Key::Space && c == ' ' || t.3.name().eq_ignore_ascii_case(&c.to_string()))
            {
                self.set_tool(t.0);
            }
        }
    }

    fn navigate(&mut self, ui: &egui::Ui, r: &egui::Response) {
        let (delta, mods, scroll, zoom) =
            ui.input(|i| (i.pointer.delta(), i.modifiers, i.smooth_scroll_delta().y, i.zoom_delta()));
        let by = |b| r.dragged_by(b);
        let left = by(PointerButton::Primary);
        let mid = by(PointerButton::Middle) || by(PointerButton::Secondary);
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            self.pivot = self.focus(p);
        }
        if (left && self.tool == Tool::Pan) || (mid && mods.shift) {
            self.camera.pan(self.pivot, delta.x as f64, delta.y as f64, self.rect);
        } else if (left && self.tool == Tool::Orbit) || mid {
            self.camera.orbit(self.pivot, delta.x as f64 * 0.007, delta.y as f64 * 0.007);
        }
        if let Some(p) = r.hover_pos() {
            let f = (-scroll as f64 * 0.004).exp() / zoom as f64;
            if (f - 1.0).abs() > 1e-6 {
                self.camera.zoom(self.focus(p), f);
            }
        }
    }

    // ---- drawing -----------------------------------------------------------------

    fn rebuild(&mut self) {
        self.rev += 1;
        self.scene = Arc::new(Scene::build(&self.model, &self.sel, self.rev));
        self.stale = false;
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.rect = rect;
        if self.stale {
            self.rebuild();
        }
        self.navigate(ui, &r);

        let ctx = ui.ctx().clone();
        let blocked = self.pending.is_some() || self.help;
        let pos = ui.input(|i| i.pointer.latest_pos()).unwrap_or(rect.center());
        let mut snap = self.snap(pos);
        if !blocked && !ctx.egui_wants_keyboard_input() {
            let before = (self.tool, self.lock, self.op.is_some());
            self.keys(&ctx, pos, &snap);
            if before != (self.tool, self.lock, self.op.is_some()) || self.stale {
                if self.stale {
                    self.rebuild();
                }
                snap = self.snap(pos);
            }
        }
        let inside = r.contains_pointer() && !blocked;
        let (pressed, released, mods, moved) = ui.input(|i| {
            (i.pointer.primary_pressed(), i.pointer.primary_released(), i.modifiers, i.pointer.delta() != egui::Vec2::ZERO)
        });
        if (inside || r.dragged()) && moved && self.typed.is_empty() {
            self.hover(pos, &snap);
        }
        if pressed && inside {
            self.press = pos;
            self.click(pos, snap);
        } else if released {
            let clicks = if r.triple_clicked() { 3 } else if r.double_clicked() { 2 } else { 1 };
            self.release(pos, snap, mods, clicks);
        } else if matches!(self.op, Some(Op::Erase { .. })) && moved {
            self.rub(pos);
        }
        r.context_menu(|ui| self.context_menu(ui));
        if self.stale {
            self.rebuild();
        }

        // Sky.
        let p = ui.painter_at(rect);
        let mut bg = egui::Mesh::default();
        let (top, low) = (Color32::from_rgb(214, 226, 238), Color32::from_rgb(246, 247, 246));
        for (q, c) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), low), (rect.left_bottom(), low)] {
            bg.colored_vertex(q, c);
        }
        bg.add_triangle(0, 1, 2);
        bg.add_triangle(0, 2, 3);
        p.add(bg);

        // Model.
        let (mut near, mut far) = (0.05, 200.0f64);
        if let Some((a, b)) = self.model.bounds() {
            let (c, rad) = ((a + b) * 0.5, a.distance(b) * 0.5);
            let d = self.camera.eye.distance(c);
            near = ((d - rad) * 0.5).clamp(0.005, 1.0).min(self.camera.eye.z.abs().max(0.1) * 0.5);
            far = far.max((d + rad) * 1.1);
        }
        let c = &self.camera;
        let view = View {
            mvp: c.matrix((rect.width() / rect.height().max(1.0)) as f64, near, far),
            light: (-c.forward() + c.right() * -0.4 + c.up() * 0.6).normalize().as_vec3(),
            size: [rect.width() * ctx.pixels_per_point(), rect.height() * ctx.pixels_per_point()],
            grid: self.grid,
            pull: Camera::depth_pull(near, far, (rect.height() * ctx.pixels_per_point()) as f64, 2.0),
        };
        let (scene, renderer) = (self.scene.clone(), self.renderer.clone());
        p.add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut r) = renderer.lock() {
                    r.paint(painter.gl(), &scene, &view, info.pixels_per_point);
                }
            })),
        });
        if inside || self.op.is_some() {
            self.overlay(&p, pos, &snap);
        }
        if let Some((a, b)) = self.measured {
            self.seg(&p, a, b, Stroke::new(1.5, Color32::from_rgb(180, 40, 140)));
            if let Some(q) = self.camera.project((a + b) * 0.5, rect) {
                label(&p, q, &self.unit.fmt(a.distance(b)));
            }
        }
        if inside {
            ctx.set_cursor_icon(match self.tool {
                Tool::Orbit | Tool::Pan => egui::CursorIcon::Grab,
                Tool::Select => egui::CursorIcon::Default,
                _ => egui::CursorIcon::Crosshair,
            });
        }
    }

    fn seg(&self, p: &egui::Painter, a: DVec3, b: DVec3, s: Stroke) {
        if let Some(q) = self.camera.project_seg(a, b, self.rect) {
            p.line_segment(q, s);
        }
    }
    fn tint_face(&self, p: &egui::Painter, id: u32, c: Color32) {
        let mut mesh = egui::Mesh::default();
        for (_, t) in self.scene.pick.iter().filter(|t| t.0 == id) {
            let q = t.map(|v| self.camera.project(v, self.rect));
            if let [Some(a), Some(b), Some(d)] = q {
                let i = mesh.vertices.len() as u32;
                [a, b, d].into_iter().for_each(|v| mesh.colored_vertex(v, c));
                mesh.add_triangle(i, i + 1, i + 2);
            }
        }
        p.add(mesh);
    }
    fn tint_item(&self, p: &egui::Painter, i: Item) {
        match i {
            Item::Face(f) => self.tint_face(p, f, Color32::from_rgba_unmultiplied(40, 120, 255, 45)),
            Item::Edge(e) => {
                let e = self.model.edge(e).unwrap();
                self.seg(p, self.model.v(e.a), self.model.v(e.b), Stroke::new(3.0, Color32::from_rgb(70, 140, 255)));
            }
        }
    }

    fn overlay(&self, p: &egui::Painter, pos: Pos2, s: &Snap) {
        let tip = |t: &str| label(p, pos + vec2(20.0, 26.0), t);
        let u = self.unit;
        let mut mark = !matches!(self.tool, Tool::Select | Tool::Erase | Tool::Paint | Tool::Orbit | Tool::Pan | Tool::PushPull);
        match &self.op {
            Some(Op::Draw { from, n }) => {
                let from = *from;
                if matches!(self.tool, Tool::Rect | Tool::Circle) {
                    let n = self.draw_plane(*n);
                    let to = self.in_plane(pos, s, from, n);
                    let pts = self.outline(from, n, to);
                    for i in 0..pts.len() {
                        self.seg(p, pts[i], pts[(i + 1) % pts.len()], Stroke::new(1.8, PREVIEW));
                    }
                    if self.tool == Tool::Circle {
                        self.seg(p, from, to, Stroke::new(1.0, Color32::GRAY));
                        tip(&format!("r {}", u.fmt(from.distance(to))));
                    } else {
                        tip(&format!("{} × {}", u.fmt(pts[0].distance(pts[1])), u.fmt(pts[1].distance(pts[2]))));
                    }
                } else {
                    let (c, w) = if let Kind::Axis(i) = s.kind {
                        (AXIS_COLORS[i], if self.lock.is_some() { 3.5 } else { 2.2 })
                    } else {
                        (PREVIEW, 1.8)
                    };
                    self.seg(p, from, s.p, Stroke::new(w, c));
                    tip(&u.fmt(from.distance(s.p)));
                }
            }
            Some(Op::Push { d, .. }) => tip(&u.fmt(d.abs())),
            Some(Op::Move { from, d, .. }) => {
                let c = if let Kind::Axis(i) = s.kind { AXIS_COLORS[i] } else { PREVIEW };
                self.seg(p, *from, *from + *d, Stroke::new(1.5, c));
                tip(&u.fmt(d.length()));
            }
            Some(Op::Band { from }) => {
                let r = Rect::from_two_pos(*from, pos);
                let c = if pos.x > from.x { Color32::from_rgb(40, 110, 230) } else { Color32::from_rgb(40, 150, 80) };
                p.rect(r, 0.0, c.gamma_multiply(0.10), Stroke::new(1.0, c), egui::StrokeKind::Middle);
            }
            Some(Op::Erase { .. }) => {}
            None => match self.tool {
                Tool::Select => self.item_at(pos).into_iter().for_each(|i| self.tint_item(p, i)),
                Tool::Move if self.sel.is_empty() && s.kind != Kind::End => {
                    self.item_at(pos).into_iter().for_each(|i| self.tint_item(p, i));
                    mark = false;
                }
                Tool::Erase => self.edge_at(pos).into_iter().for_each(|i| self.tint_item(p, Item::Edge(i))),
                Tool::PushPull => {
                    self.face_at(pos).into_iter().for_each(|f| self.tint_item(p, Item::Face(f)));
                }
                Tool::Paint => {
                    let c = self.color.unwrap_or([245, 245, 240]);
                    let c = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 170);
                    self.face_at(pos).into_iter().for_each(|f| self.tint_face(p, f, c));
                }
                _ => {}
            },
        }
        if !mark {
            return;
        }
        let Some(q) = self.camera.project(s.p, self.rect) else { return };
        let (c, name) = match s.kind {
            Kind::End => (Color32::from_rgb(30, 170, 80), self.t("Uç nokta", "Endpoint")),
            Kind::Mid => (Color32::from_rgb(20, 170, 200), self.t("Orta nokta", "Midpoint")),
            Kind::Edge => (Color32::from_rgb(214, 48, 49), self.t("Kenar üzerinde", "On edge")),
            Kind::Face => (Color32::from_rgb(40, 90, 220), self.t("Yüzey üzerinde", "On face")),
            Kind::Axis(i) => (
                AXIS_COLORS[i],
                [self.t("X ekseninde", "On X axis"), self.t("Y ekseninde", "On Y axis"), self.t("Z ekseninde", "On Z axis")][i],
            ),
            Kind::Free => return,
        };
        p.circle(q, 4.5, c, Stroke::new(1.5, Color32::WHITE));
        p.text(pos + vec2(20.0, 8.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.0), c);
    }

    fn context_menu(&mut self, ui: &mut egui::Ui) {
        let has = !self.sel.is_empty();
        if !has {
            ui.weak(self.t("Önce bir şey seç", "Select something first"));
        }
        if ui.add_enabled(has, egui::Button::new(self.t("Bağlı olanları seç", "Select connected"))).clicked() {
            self.select_connected();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new(self.t("Yüzeyleri ters çevir", "Reverse faces"))).clicked() {
            self.reverse();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new(self.t("Sil", "Delete"))).clicked() {
            self.delete();
            ui.close();
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            let item = |ui: &mut egui::Ui, on: bool, text: &str, key: &str| {
                let b = ui.add_enabled(on, egui::Button::new(text).shortcut_text(key)).clicked();
                if b {
                    ui.close();
                }
                b
            };
            ui.menu_button(self.t("Dosya", "File"), |ui| {
                if item(ui, true, self.t("Yeni", "New"), "Ctrl+N") {
                    self.request(Pending::New, &ctx);
                }
                if item(ui, true, self.t("Aç…", "Open…"), "Ctrl+O") {
                    self.request(Pending::Open, &ctx);
                }
                ui.separator();
                if item(ui, true, self.t("Kaydet", "Save"), "Ctrl+S") {
                    self.save(false);
                }
                if item(ui, true, self.t("Farklı kaydet…", "Save as…"), "Ctrl+Shift+S") {
                    self.save(true);
                }
                ui.separator();
                let full = self.model.faces().next().is_some();
                if item(ui, full, self.t("STL olarak aktar…", "Export STL…"), "") {
                    self.export("stl");
                }
                if item(ui, full, self.t("OBJ olarak aktar…", "Export OBJ…"), "") {
                    self.export("obj");
                }
            });
            ui.menu_button(self.t("Düzen", "Edit"), |ui| {
                if item(ui, !self.undo.is_empty(), self.t("Geri al", "Undo"), "Ctrl+Z") {
                    self.step(true);
                }
                if item(ui, !self.redo.is_empty(), self.t("Yinele", "Redo"), "Ctrl+Y") {
                    self.step(false);
                }
                ui.separator();
                if item(ui, true, self.t("Tümünü seç", "Select all"), "Ctrl+A") {
                    self.set_tool(Tool::Select);
                    self.select_all();
                }
                if item(ui, !self.sel.is_empty(), self.t("Sil", "Delete"), "Del") {
                    self.delete();
                }
                if item(ui, !self.sel.is_empty(), self.t("Yüzeyleri ters çevir", "Reverse faces"), "") {
                    self.reverse();
                }
            });
            ui.menu_button(self.t("Görünüm", "View"), |ui| {
                if item(ui, true, self.t("Tümünü göster", "Zoom to fit"), "Z") {
                    self.fit();
                }
                ui.separator();
                let q = std::f64::consts::FRAC_PI_2;
                for (tr, en, yaw, pitch) in [
                    ("İzometrik", "Isometric", 1.05, -0.45),
                    ("Üst", "Top", q, -q + 1e-4),
                    ("Ön", "Front", q, 0.0),
                    ("Sağ", "Right", 2.0 * q, 0.0),
                    ("Arka", "Back", -q, 0.0),
                    ("Sol", "Left", 0.0, 0.0),
                ] {
                    if item(ui, true, self.t(tr, en), "") {
                        self.view(yaw, pitch);
                    }
                }
                ui.separator();
                let name = self.t("Izgara ve eksenler", "Grid and axes");
                ui.checkbox(&mut self.grid, name);
            });
            ui.menu_button(self.t("Ayarlar", "Settings"), |ui| {
                ui.label(self.t("Birim", "Units"));
                for u in Unit::ALL {
                    ui.radio_value(&mut self.unit, u, u.name());
                }
                ui.separator();
                ui.radio_value(&mut self.turkish, true, "Türkçe");
                ui.radio_value(&mut self.turkish, false, "English");
            });
            if ui.button(self.t("Yardım", "Help")).clicked() {
                self.help = true;
            }
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add_space(4.0);
        for (t, tr, en, key) in TOOLS {
            if matches!(t, Tool::Line | Tool::PushPull | Tool::Paint | Tool::Orbit) {
                ui.add_space(2.0);
                ui.separator();
            }
            let name = format!("{} ({})", self.t(tr, en), if key == Key::Space { self.t("Boşluk", "Space") } else { key.name() });
            let (rect, r) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
            let on = self.tool == t;
            if on || r.hovered() {
                let c = if on { Color32::from_rgb(205, 224, 252) } else { Color32::from_rgb(230, 233, 237) };
                ui.painter().rect_filled(rect, 6.0, c);
            }
            icons::draw(ui.painter(), Rect::from_center_size(rect.center(), vec2(24.0, 24.0)), t, Color32::from_rgb(45, 52, 64));
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
            if r.on_hover_text(name).clicked() {
                self.set_tool(t);
            }
        }
    }

    fn side(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.strong(self.t("Renkler", "Colours"));
        egui::Grid::new("palette").spacing([5.0, 5.0]).show(ui, |ui| {
            for (i, c) in PALETTE.into_iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(32.0, 24.0), Sense::click());
                ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(c[0], c[1], c[2]));
                let on = self.color == Some(c);
                let s = if on { Stroke::new(2.0, Color32::from_rgb(40, 110, 230)) } else { Stroke::new(1.0, Color32::from_gray(190)) };
                ui.painter().rect_stroke(rect, 4.0, s, egui::StrokeKind::Inside);
                if r.clicked() {
                    self.color = Some(c);
                    self.set_tool(Tool::Paint);
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal(|ui| {
            let mut c = self.color.unwrap_or([245, 245, 240]);
            if ui.color_edit_button_srgb(&mut c).changed() {
                self.color = Some(c);
                self.set_tool(Tool::Paint);
            }
            if ui.selectable_label(self.color.is_none(), self.t("Boyayı kaldır", "Remove paint")).clicked() {
                self.color = None;
                self.set_tool(Tool::Paint);
            }
        });
        ui.separator();
        ui.strong(self.t("Bilgi", "Info"));
        let u = self.unit;
        let (mut area, mut len, mut nf, mut ne) = (0.0, 0.0, 0, 0);
        for i in &self.sel {
            match *i {
                Item::Face(f) => {
                    area += self.model.face(f).map_or(0.0, |f| self.model.area(f));
                    nf += 1;
                }
                Item::Edge(e) => {
                    len += self.model.edge(e).map_or(0.0, |e| self.model.v(e.a).distance(self.model.v(e.b)));
                    ne += 1;
                }
            }
        }
        if nf + ne == 0 {
            ui.weak(self.t("Seçim yok", "Nothing selected"));
        }
        if nf > 0 {
            ui.label(format!("{nf} {}: {area:.3} m²", self.t("yüzey", "faces")));
        }
        if ne > 0 {
            ui.label(format!("{ne} {}: {}", self.t("kenar", "edges"), u.fmt(len)));
        }
        if let Some((a, b)) = self.model.bounds() {
            let d = b - a;
            ui.add_space(6.0);
            ui.label(self.t("Model boyutu", "Model size"));
            ui.label(format!("X {}\nY {}\nZ {}", u.fmt(d.x), u.fmt(d.y), u.fmt(d.z)));
            if let Some(v) = self.scene.volume {
                ui.label(format!("{}: {v:.3} m³", self.t("Hacim", "Volume")));
            }
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let hint = match (self.tool, &self.op) {
            _ if !self.note.is_empty() => self.note.clone(),
            (Tool::Select, _) => self.t("Tıkla: seç · Çift tıkla: kenarlarıyla · Üç kez tıkla: hepsi · Sürükle: kutu", "Click: select · Double: with edges · Triple: all connected · Drag: box").into(),
            (Tool::Line, None) => self.t("Başlangıç noktasını tıkla", "Click the start point").into(),
            (Tool::Line, _) => self.t("Bitişi tıkla ya da uzunluk yaz + Enter · Ok tuşları: eksene kilitle · Esc: bitir", "Click the end, or type a length + Enter · Arrows: lock axis · Esc: finish").into(),
            (Tool::Rect, None) => self.t("İlk köşeyi tıkla", "Click the first corner").into(),
            (Tool::Rect, _) => self.t("Karşı köşeyi tıkla ya da 3;4 yaz + Enter · Ok tuşları: düzlemi çevir", "Click the opposite corner, or type 3;4 + Enter · Arrows: turn the plane").into(),
            (Tool::Circle, None) => self.t("Merkezi tıkla · 36s + Enter: kenar sayısı", "Click the centre · 36s + Enter: segments").into(),
            (Tool::Circle, _) => self.t("Yarıçapı göster ya da yaz + Enter · Ok tuşları: düzlemi çevir", "Set the radius or type it + Enter · Arrows: turn the plane").into(),
            (Tool::PushPull, None) => self.t("Bir yüzeyi tıkla · Çift tıkla: son mesafeyi tekrarla", "Click a face · Double-click: repeat last distance").into(),
            (Tool::PushPull, _) => self.t("Mesafeyi göster ya da yaz + Enter", "Set the distance or type it + Enter").into(),
            (Tool::Move, None) => self.t("Seçimi, köşeyi, kenarı ya da yüzeyi tutup taşı", "Grab the selection, a corner, an edge or a face").into(),
            (Tool::Move, _) => self.t("Hedefi tıkla ya da mesafe yaz + Enter · Ok tuşları: eksene kilitle", "Click the target or type a distance + Enter · Arrows: lock axis").into(),
            (Tool::Erase, _) => self.t("Silinecek kenarların üzerinden geç", "Drag over edges to erase them").into(),
            (Tool::Paint, _) => self.t("Boyanacak yüzeyi tıkla", "Click a face to paint").into(),
            (Tool::Measure, _) => self.t("İki noktayı tıkla", "Click two points").into(),
            (Tool::Orbit, _) => self.t("Sürükle: döndür (her araçta orta ya da sağ tuş)", "Drag to orbit (middle or right button in any tool)").into(),
            (Tool::Pan, _) => self.t("Sürükle: kaydır (her araçta Shift + orta tuş)", "Drag to pan (Shift + middle button in any tool)").into(),
        };
        ui.horizontal(|ui| {
            ui.label(hint);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = if self.typed.is_empty() { "—".into() } else { format!("{}▏", self.typed) };
                egui::Frame::NONE.fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_gray(180))).inner_margin(vec2(8.0, 2.0)).show(ui, |ui| {
                    ui.set_min_width(90.0);
                    ui.monospace(text);
                });
                ui.label(self.t("Ölçü", "Measure"));
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.pending {
            let r = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                ui.heading(self.t("Kaydedilmemiş değişiklikler var", "You have unsaved changes"));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(self.t("Kaydet", "Save")).clicked() && self.save(false) {
                        self.perform(p, ctx);
                    }
                    if ui.button(self.t("Kaydetme", "Don't save")).clicked() {
                        self.perform(p, ctx);
                    }
                    if ui.button(self.t("Vazgeç", "Cancel")).clicked() {
                        self.pending = None;
                    }
                });
            });
            if r.should_close() {
                self.pending = None;
            }
        }
        if self.help {
            let r = egui::Modal::new(egui::Id::unique("help")).show(ctx, |ui| {
                ui.heading(self.t("Kısayollar", "Shortcuts"));
                egui::Grid::new("keys").num_columns(2).spacing([24.0, 5.0]).show(ui, |ui| {
                    for (_, tr, en, k) in TOOLS {
                        ui.monospace(if k == Key::Space { self.t("Boşluk", "Space") } else { k.name() });
                        ui.label(self.t(tr, en));
                        ui.end_row();
                    }
                    for (k, tr, en) in [
                        ("→ ← ↑", "X / Y / Z eksenine kilitle", "Lock to X / Y / Z"),
                        ("0-9 Enter", "Tam ölçü gir (2,5 · 250cm · 3;4)", "Exact size (2.5 · 250cm · 3;4)"),
                        ("Z", "Tümünü göster", "Zoom to fit"),
                        ("Esc", "İptal", "Cancel"),
                    ] {
                        ui.monospace(k);
                        ui.label(self.t(tr, en));
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                if ui.button(self.t("Kapat", "Close")).clicked() {
                    self.help = false;
                }
            });
            if r.should_close() {
                self.help = false;
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools").resizable(false).exact_size(52.0).show(ui, |ui| self.toolbar(ui));
        egui::Panel::right("side").resizable(false).exact_size(200.0).show(ui, |ui| self.side(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.viewport(ui));
        self.dialogs(&ctx);

        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let title = format!("{}{} — sketch-down", if self.dirty { "● " } else { "" }, name.as_deref().unwrap_or(self.t("Adsız", "Untitled")));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let (Some(gl), Ok(r)) = (gl, self.renderer.lock()) {
            r.destroy(gl);
        }
    }
}

fn label(p: &egui::Painter, at: Pos2, text: &str) {
    let g = p.layout_no_wrap(text.into(), egui::FontId::proportional(13.0), Color32::WHITE);
    let r = Rect::from_min_size(at, g.size()).expand2(vec2(6.0, 3.0));
    p.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(30, 34, 42, 215));
    p.galley(at, g, Color32::WHITE);
}
fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = if d.length_sq() > 0.0 { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t).distance(p)
}
/// Segment/rectangle overlap (Liang–Barsky).
fn touches(r: Rect, a: Pos2, b: Pos2) -> bool {
    let (mut t0, mut t1, d) = (0.0f32, 1.0f32, b - a);
    for (p, q) in [(-d.x, a.x - r.left()), (d.x, r.right() - a.x), (-d.y, a.y - r.top()), (d.y, r.bottom() - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    t0 <= t1
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// `cargo test --release -- --ignored --nocapture speed`
    #[test]
    #[ignore = "benchmark"]
    fn speed() {
        let time = |name: &str, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            println!("{name:<28} {:>9.3} ms", t.elapsed().as_secs_f64() * 1e3);
        };
        // A 60 x 60 field of separate boxes: 3600 solids, 21600 faces, 43200 edges.
        let mut verts = String::new();
        let (mut edges, mut faces, mut n) = (vec![], vec![], 0);
        for i in 0..3600 {
            let (x, y) = ((i % 60) as f64 * 2.0, (i / 60) as f64 * 2.0);
            for z in [0.0, 1.0] {
                for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    verts += &format!("{}[{},{},{z}]", if verts.is_empty() { "" } else { "," }, x + a, y + b);
                }
            }
            for k in 0..4 {
                let j = (k + 1) % 4;
                for (a, b) in [(k, j), (k + 4, j + 4), (k, k + 4)] {
                    edges.push(format!("{{\"a\":{},\"b\":{}}}", n + a, n + b));
                }
                let nrm = ["0,-1,0", "1,0,0", "0,1,0", "-1,0,0"][k];
                faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[{nrm}]}}", n + k, n + j, n + j + 4, n + k + 4));
            }
            faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[0,0,1]}}", n + 4, n + 5, n + 6, n + 7));
            faces.push(format!("{{\"loops\":[[{},{},{},{}]],\"n\":[0,0,-1]}}", n + 3, n + 2, n + 1, n));
            n += 8;
        }
        let json = format!("{{\"verts\":[{verts}],\"edges\":[{}],\"faces\":[{}]}}", edges.join(","), faces.join(","));
        let mut m = Model::default();
        time("load", &mut || m = Model::from_json(&json).unwrap());
        let mut scene = Scene::default();
        time("build scene", &mut || scene = Scene::build(&m, &HashSet::new(), 1));
        let ray = Ray { o: DVec3::new(60.5, 60.5, 50.0), d: -DVec3::Z };
        let mut hit = None;
        time("pick", &mut || hit = scene.raycast(&ray, |_| false));
        time("undo snapshot", &mut || drop(std::hint::black_box(m.clone())));
        time("push/pull", &mut || { m.push_pull(hit.unwrap().1, 1.0); });
        assert!((m.volume().unwrap() - 3601.0).abs() < 1e-6);
        time("draw a line", &mut || m.draw(&[(DVec3::new(60.0, 60.0, 2.0), DVec3::new(61.0, 61.0, 2.0))], false));
    }

    #[test]
    fn band_overlap() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(10., 10.));
        assert!(touches(r, pos2(-5., 5.), pos2(15., 5.)));
        assert!(touches(r, pos2(2., 2.), pos2(3., 3.)));
        assert!(!touches(r, pos2(-5., 5.), pos2(5., 25.)));
        assert!(!touches(r, pos2(20., 0.), pos2(20., 10.)));
    }
}
