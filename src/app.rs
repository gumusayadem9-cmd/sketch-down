//! Application state, tools and user interface.

use crate::{
    camera::Camera,
    doc::{Doc, Inst, Place},
    export,
    geom::{Basis, EPS, Plane, Ray, segment_cross},
    icons,
    model::Model,
    render::{Hit, Item, Renderer, Scene, View},
    units::Unit,
};
use eframe::egui::{self, Color32, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, vec2};
use eframe::{egui_glow, glow};
use glam::{DAffine3, DVec3};
use std::collections::{HashMap, HashSet};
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
    /// Normal of the surface under the pointer.
    n: Option<DVec3>,
}

/// An operation in progress between its first and last click.
enum Op {
    /// Line, rectangle, circle, tape.
    Draw { from: DVec3, n: DVec3 },
    Push { base: Doc, face: u32, from: DVec3, n: DVec3, d: f64 },
    Move { base: Doc, grab: Grab, from: DVec3, d: DVec3 },
    /// A component instance waiting to be put down.
    Place { def: usize },
    /// Selection rectangle.
    Band { from: Pos2 },
    Erase { base: Doc },
}

/// What the move tool holds.
struct Grab {
    verts: HashSet<u32>,
    items: HashSet<Item>,
    insts: HashSet<u32>,
}

/// Selected items by kind.
#[derive(Default)]
struct Parts {
    faces: HashSet<u32>,
    edges: HashSet<u32>,
    insts: HashSet<u32>,
}

impl Parts {
    fn of<'a>(items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut p = Self::default();
        for i in items {
            match *i {
                Item::Face(f) => p.faces.insert(f),
                Item::Edge(e) => p.edges.insert(e),
                Item::Inst(i) => p.insts.insert(i),
                Item::Outside => false,
            };
        }
        p
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    New,
    Open,
    Quit,
}

pub struct App {
    doc: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    sel: HashSet<Item>,
    tool: Tool,
    op: Option<Op>,
    lock: Option<usize>,
    typed: String,
    press: Pos2,
    /// The current press began in the viewport.
    held: bool,
    pivot: DVec3,
    last_push: f64,
    sides: usize,
    color: Option<[u8; 3]>,
    measured: Option<(DVec3, DVec3)>,

    camera: Camera,
    rect: Rect,
    /// The active model, and everything around it.
    scene: Arc<Scene>,
    rest: Arc<Scene>,
    rev: u64,
    stale: bool,
    stale_rest: bool,
    volume: Option<f64>,
    /// Move leaves the original behind.
    copy: bool,
    /// Edges of what is being copied or placed, relative to its start.
    ghost: Vec<(DVec3, DVec3)>,
    cmd_down: bool,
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
            doc: Doc::default(),
            undo: vec![],
            redo: vec![],
            sel: HashSet::new(),
            tool: Tool::Rect,
            op: None,
            lock: None,
            typed: String::new(),
            press: Pos2::ZERO,
            held: false,
            pivot: DVec3::ZERO,
            last_push: 0.0,
            sides: 24,
            color: Some(PALETTE[4]),
            measured: None,
            camera: Camera::default(),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)),
            scene: Arc::default(),
            rest: Arc::default(),
            rev: 0,
            stale: true,
            stale_rest: true,
            volume: None,
            copy: false,
            ghost: vec![],
            cmd_down: false,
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

    fn commit(&mut self, before: Doc) {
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
        let (m, n) = (&self.doc.model, self.doc.insts.len());
        self.sel.retain(|i| match i {
            Item::Inst(i) => (*i as usize) < n,
            Item::Outside => false,
            Item::Edge(e) => m.edge(*e).is_some(),
            Item::Face(f) => m.face(*f).is_some(),
        });
        self.stale = true;
        self.stale_rest = true;
    }
    fn edit(&mut self, f: impl FnOnce(&mut Model)) {
        self.edit_doc(|d| f(&mut d.model));
    }
    fn edit_doc<T>(&mut self, f: impl FnOnce(&mut Doc) -> T) -> T {
        let before = self.doc.clone();
        let r = f(&mut self.doc);
        self.commit(before);
        r
    }
    fn origin(&self) -> DVec3 {
        self.doc.xf().translation
    }
    /// Keeps the view still when the coordinate origin changes with the active group.
    fn reframe(&mut self, old: DVec3) {
        let d = old - self.origin();
        self.camera.eye += d;
        self.pivot += d;
        self.sel.clear();
        self.touch();
        self.rebuild();
    }
    fn step(&mut self, back: bool) {
        self.cancel();
        let old = self.origin();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(m) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, m));
            self.dirty = true;
            self.reframe(old);
        }
    }
    fn cancel(&mut self) {
        if let Some(Op::Push { base, .. } | Op::Move { base, .. } | Op::Erase { base }) = self.op.take() {
            self.doc = base;
            self.touch();
        }
        self.copy = false;
        self.ghost.clear();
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
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Doc::from_json(&s)) {
            Ok(m) => {
                self.reset(m);
                self.path = Some(p);
                self.fit();
            }
            Err(e) => self.note = format!("{}: {e}", self.t("Açılamadı", "Could not open")),
        }
    }
    fn reset(&mut self, d: Doc) {
        self.cancel();
        let old = self.origin();
        self.doc = d;
        self.reframe(old);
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
        let res = self.doc
            .to_json()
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
            std::fs::write(&p, export::stl(&self.doc.flat()))
        } else {
            let mtl = p.with_extension("mtl");
            let name = mtl.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (o, m) = export::obj(&self.doc.flat(), &name);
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
            Pending::New => self.reset(Doc::default()),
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

    // ---- groups and components ---------------------------------------------------

    fn make_group(&mut self, component: bool) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if self.sel.is_empty() {
            self.note = self.t("Önce bir şey seç", "Select something first").into();
            return;
        }
        let stem = if component { self.t("Bileşen", "Component") } else { self.t("Grup", "Group") };
        let new = self.edit_doc(|d| d.make_group(&p.faces, &p.edges, &p.insts, component, stem));
        self.sel = new.map(|i| Item::Inst(i as u32)).into_iter().collect();
        self.set_tool(Tool::Select);
    }
    fn explode(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        if !p.insts.is_empty() {
            self.edit_doc(|d| d.explode(&p.insts));
            self.sel.clear();
        }
    }
    fn make_unique(&mut self) {
        self.cancel();
        let p = Parts::of(&self.sel);
        self.edit_doc(|d| p.insts.iter().for_each(|&i| d.make_unique(i as usize)));
    }
    fn open_group(&mut self, i: u32) {
        self.cancel();
        let old = self.origin();
        self.doc.enter(i as usize);
        self.reframe(old);
        self.set_tool(Tool::Select);
    }
    fn exit(&mut self) -> bool {
        self.cancel();
        let old = self.origin();
        let left = self.doc.exit();
        if left {
            self.reframe(old);
        }
        left
    }
    /// Starts putting down another instance of a component.
    fn place(&mut self, def: usize) {
        self.set_tool(Tool::Move);
        self.cancel();
        self.ghost = self.def_edges(def);
        self.op = Some(Op::Place { def });
    }
    fn def_edges(&self, def: usize) -> Vec<(DVec3, DVec3)> {
        let mut v = vec![];
        self.doc.visit(def, DAffine3::IDENTITY, &mut |m, xf| v.extend(model_edges(m, &xf)));
        v
    }
    fn toggle_copy(&mut self) {
        let Some(Op::Move { base, grab, d, .. }) = &mut self.op else { return };
        if grab.items.is_empty() {
            return;
        }
        self.copy = !self.copy;
        let p = Parts::of(&grab.items);
        let mut ghost = model_edges(&base.model.extract(&p.faces, &p.edges), &DAffine3::IDENTITY);
        let held: Vec<Inst> = p.insts.iter().map(|&i| base.insts[i as usize]).collect();
        // Redo the move under the new mode.
        let by = std::mem::replace(d, DVec3::splat(f64::MAX));
        for i in held {
            ghost.extend(self.def_edges(i.def).into_iter().map(|(a, b)| (i.xf.transform_point3(a), i.xf.transform_point3(b))));
        }
        self.ghost = if self.copy { ghost } else { vec![] };
        self.set_move(by);
    }

    // ---- picking and inference ------------------------------------------------

    /// Extent of everything visible.
    fn bounds(&self) -> Option<(DVec3, DVec3)> {
        [self.scene.bounds, self.rest.bounds].into_iter().flatten().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
    fn raycast(&self, ray: &Ray, skip: impl Fn(Item) -> bool) -> Option<Hit> {
        match (self.scene.raycast(ray, &skip), self.rest.raycast(ray, &skip)) {
            // A face drawn on a group's surface is as far away as the group; it wins.
            (Some(own), Some(other)) if other.t < own.t * (1.0 - 1e-6) - EPS => Some(other),
            (own, other) => own.or(other),
        }
    }
    fn fit(&mut self) {
        if self.stale || self.stale_rest {
            self.rebuild();
        }
        match self.bounds() {
            Some((a, b)) => self.camera.fit(a, b),
            None => self.camera = Camera::default(),
        }
    }
    fn view(&mut self, yaw: f64, pitch: f64) {
        (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
        self.fit();
        if self.bounds().is_none() {
            (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
            self.camera.fit(DVec3::splat(-2.0), DVec3::splat(3.0));
        }
    }
    fn hidden(&self, p: DVec3, skip: &impl Fn(Item) -> bool) -> bool {
        let v = p - self.camera.eye;
        let len = v.length();
        let hit = self.raycast(&Ray { o: self.camera.eye, d: v / len }, skip);
        hit.is_some_and(|h| h.t < len * (1.0 - 1e-4) - 1e-4)
    }

    fn snap(&self, pos: Pos2) -> Snap {
        let none = HashSet::new();
        let (anchor, moving, insts) = match &self.op {
            Some(Op::Draw { from, .. }) => (Some(*from), &none, &none),
            Some(Op::Move { from, .. }) if self.copy => (Some(*from), &none, &none),
            Some(Op::Move { from, grab, .. }) => (Some(*from), &grab.verts, &grab.insts),
            _ => (None, &none, &none),
        };
        // Geometry being dragged must not attract the pointer.
        let m = &self.doc.model;
        let skip = |i: Item| match i {
            Item::Face(f) => {
                !moving.is_empty()
                    && m.face(f).is_none_or(|f| f.loops.iter().flatten().any(|v| moving.contains(v)))
            }
            Item::Inst(i) => insts.contains(&i),
            _ => false,
        };
        let free = self.snap_free(pos, anchor, moving, &skip);
        let (Some(a), Some(i)) = (anchor, self.lock) else { return free };
        let shape = matches!(self.tool, Tool::Rect | Tool::Circle);
        if shape {
            return free;
        }
        if let Some(p) = self.axis_meets_edge(pos, a, i, moving, &skip) {
            return Snap { p, kind: Kind::Axis(i), n: None };
        }
        let s = match free.kind {
            Kind::Free | Kind::Axis(_) => {
                self.camera.ray(pos, self.rect).closest_on_line(a, AXES[i]).unwrap_or(0.0)
            }
            _ => (free.p - a).dot(AXES[i]),
        };
        Snap { p: a + AXES[i] * s, kind: Kind::Axis(i), n: None }
    }

    /// Hard edges tools can refer to: the active model's and those of its surroundings.
    fn snap_edges<'a>(
        &'a self,
        moving: &'a HashSet<u32>,
        skip: &'a impl Fn(Item) -> bool,
    ) -> impl Iterator<Item = (DVec3, DVec3, bool)> + 'a {
        let m = &self.doc.model;
        let own = m
            .edges()
            .filter(|(_, e)| !e.soft && !moving.contains(&e.a) && !moving.contains(&e.b))
            .map(|(_, e)| (m.v(e.a), m.v(e.b), e.curve));
        own.chain(self.rest.edges.iter().filter(|e| !skip(e.0)).map(|e| (e.1, e.2, e.3)))
    }

    /// Where the axis through `a` crosses an edge near the pointer, so lines end exactly on it.
    fn axis_meets_edge(
        &self,
        pos: Pos2,
        a: DVec3,
        axis: usize,
        moving: &HashSet<u32>,
        skip: &impl Fn(Item) -> bool,
    ) -> Option<DVec3> {
        self.snap_edges(moving, skip)
            .filter_map(|(p, q, _)| {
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

    fn snap_free(&self, pos: Pos2, anchor: Option<DVec3>, moving: &HashSet<u32>, skip: &impl Fn(Item) -> bool) -> Snap {
        let (cam, rect, m) = (&self.camera, self.rect, &self.doc.model);
        let ray = cam.ray(pos, rect);
        let near = |p: DVec3, r: f32| cam.project(p, rect).map(|q| q.distance(pos)).filter(|d| *d < r);
        let closest_visible = |mut c: Vec<(f32, DVec3)>| {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.into_iter().take(8).find(|(_, p)| !self.hidden(*p, skip)).map(|x| x.1)
        };
        let hit = self.raycast(&ray, skip);
        let n = hit.map(|h| h.n);

        let mut ends: Vec<(f32, DVec3)> =
            m.verts().filter(|(i, _)| !moving.contains(i)).filter_map(|(_, p)| Some((near(p, 10.0)?, p))).collect();
        ends.extend(self.rest.verts.iter().filter(|v| !skip(v.0)).filter_map(|v| Some((near(v.1, 10.0)?, v.1))));
        ends.extend(near(DVec3::ZERO, 10.0).map(|d| (d, DVec3::ZERO)));
        ends.extend(anchor.and_then(|a| Some((near(a, 6.0)?, a))));
        if let Some(p) = closest_visible(ends) {
            return Snap { p, kind: Kind::End, n };
        }
        let (mut mids, mut on) = (vec![], vec![]);
        for (a, b, curve) in self.snap_edges(moving, skip) {
            let Some([p, q]) = cam.project_seg(a, b, rect) else { continue };
            let d = seg_dist(pos, p, q);
            if d > 8.0 {
                continue;
            }
            let c = (a + b) * 0.5;
            if !curve && let Some(d) = near(c, 8.0) {
                mids.push((d, c));
            }
            let len = a.distance(b);
            if let Some(s) = ray.closest_on_line(a, (b - a) / len) {
                on.push((d, a + (b - a) / len * s.clamp(0.0, len)));
            }
        }
        if let Some(p) = closest_visible(mids) {
            return Snap { p, kind: Kind::Mid, n };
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
                let p = self.axis_meets_edge(pos, a, i, moving, skip).unwrap_or(p);
                return Snap { p, kind: Kind::Axis(i), n };
            }
        }
        if let Some(p) = on {
            return Snap { p, kind: Kind::Edge, n };
        }
        if let Some(h) = hit {
            return Snap { p: ray.at(h.t), kind: Kind::Face, n };
        }
        let p = self.empty_space(&ray, anchor.unwrap_or(DVec3::ZERO));
        Snap { p, kind: Kind::Free, n: None }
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

    /// The edge under the pointer: one of the active model, or its owner when it lies elsewhere.
    fn edge_at(&self, pos: Pos2) -> Option<Item> {
        let ray = self.camera.ray(pos, self.rect);
        let m = &self.doc.model;
        let own = m.edges().filter(|(_, e)| !e.soft).map(|(i, e)| (Item::Edge(i), m.v(e.a), m.v(e.b)));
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
    fn surface_at(&self, pos: Pos2) -> Option<Item> {
        self.raycast(&self.camera.ray(pos, self.rect), |_| false).map(|h| h.item)
    }
    /// The active model's face under the pointer, unless something else covers it.
    fn face_at(&self, pos: Pos2) -> Option<u32> {
        if let Some(Item::Face(f)) = self.surface_at(pos) { Some(f) } else { None }
    }
    fn item_at(&self, pos: Pos2) -> Option<Item> {
        self.edge_at(pos).or_else(|| self.surface_at(pos)).filter(|i| *i != Item::Outside)
    }
    /// Point the camera moves around.
    fn focus(&self, pos: Pos2) -> DVec3 {
        let ray = self.camera.ray(pos, self.rect);
        if let Some(h) = self.raycast(&ray, |_| false) {
            return ray.at(h.t);
        }
        let c = self.bounds().map_or(DVec3::ZERO, |(a, b)| (a + b) * 0.5);
        self.empty_space(&ray, c)
    }

    fn item_verts(&self, items: &HashSet<Item>) -> HashSet<u32> {
        let mut v = HashSet::new();
        for i in items {
            match *i {
                Item::Edge(e) => v.extend(self.doc.model.edge(e).map(|e| [e.a, e.b]).into_iter().flatten()),
                Item::Face(f) => v.extend(self.doc.model.face(f).into_iter().flat_map(|f| f.loops.iter().flatten())),
                Item::Inst(_) | Item::Outside => {}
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
        let before = self.doc.model.faces().count();
        self.edit(|m| m.draw(&[(a, b)], false));
        self.lock = None;
        // Closing a face ends the chain, as in SketchUp.
        let closed = self.doc.model.faces().count() != before;
        self.op = (!closed).then_some(Op::Draw { from: b, n: DVec3::Z });
    }

    fn set_push(&mut self, dist: f64) {
        if let Some(Op::Push { base, face, d, .. }) = &mut self.op
            && (dist - *d).abs() > 1e-9
        {
            *d = dist;
            self.doc.model = base.model.clone();
            self.doc.model.push_pull(*face, dist);
            self.stale = true;
            // Other copies of the component follow live.
            self.stale_rest |= self.doc.depth() > 0 && self.doc.count(self.doc.active()) > 1;
        }
    }
    fn set_move(&mut self, delta: DVec3) {
        if let Some(Op::Move { base, grab, d, .. }) = &mut self.op
            && delta.distance(*d) > 1e-9
        {
            *d = delta;
            self.doc = base.clone();
            self.stale = true;
            self.stale_rest = !grab.insts.is_empty() || self.doc.depth() > 0;
            if !self.copy {
                self.doc.model.translate(&grab.verts, delta);
                self.doc.transform_insts(&grab.insts, &DAffine3::from_translation(delta));
            }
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
            Some(Op::Move { base, grab, d, .. }) if d.length() > 1e-6 && self.copy => {
                let p = Parts::of(&grab.items);
                let by = DAffine3::from_translation(d);
                self.doc.model.append(&base.model.extract(&p.faces, &p.edges), &by);
                self.sel = self.doc.copy_insts(&p.insts, &by).into_iter().map(Item::Inst).collect();
                self.commit(base);
            }
            Some(Op::Move { base, d, .. }) if d.length() > 1e-6 => {
                if base.model.edges().count() != self.doc.model.edges().count() {
                    self.sel.clear();
                }
                self.commit(base);
            }
            Some(Op::Push { base, .. } | Op::Move { base, .. }) => {
                self.doc = base;
                self.touch();
            }
            _ => {}
        }
        self.lock = None;
        self.copy = false;
        self.ghost.clear();
    }

    /// Updates the live operation for the current pointer position.
    fn hover(&mut self, pos: Pos2, s: &Snap) {
        match &self.op {
            Some(Op::Push { base, from, n, .. }) => {
                let (from, n) = (*from, *n);
                // Heights of other corners are available as references, except the face's own.
                let level = base
                    .model
                    .verts()
                    .map(|(_, p)| p)
                    .chain(self.rest.verts.iter().map(|v| v.1))
                    .filter(|p| (*p - from).dot(n).abs() > 1e-6)
                    .filter_map(|p| {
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
                    let n = s.n.unwrap_or(DVec3::Z);
                    self.op = Some(Op::Draw { from: s.p, n });
                }
            },
            Tool::PushPull => {
                if self.op.is_some() {
                    self.finish_live();
                } else if let Some(face) = self.face_at(pos) {
                    let f = self.doc.model.face(face).unwrap();
                    let from = self
                        .camera
                        .ray(pos, self.rect)
                        .plane(&self.doc.model.plane(f))
                        .map_or(s.p, |t| self.camera.ray(pos, self.rect).at(t));
                    self.op = Some(Op::Push { base: self.doc.clone(), face, from, n: f.n, d: 0.0 });
                } else {
                    self.hint_locked(pos);
                }
            }
            Tool::Move => {
                if let Some(Op::Place { def }) = self.op {
                    self.op = None;
                    self.ghost.clear();
                    if self.doc.can_place(def) {
                        self.edit_doc(|d| d.insts.push(Inst { def, xf: DAffine3::from_translation(s.p) }));
                        self.sel = HashSet::from([Item::Inst(self.doc.insts.len() as u32 - 1)]);
                    }
                    return;
                }
                if self.op.is_some() {
                    self.finish_live();
                    return;
                }
                let mut items = self.sel.clone();
                let mut ids = self.item_verts(&items);
                if items.is_empty() {
                    let corner = (s.kind == Kind::End)
                        .then(|| self.doc.model.verts().find(|(_, p)| p.distance(s.p) < 1e-6).map(|x| x.0))
                        .flatten();
                    ids = match corner {
                        Some(v) => HashSet::from([v]),
                        None => {
                            items = self.item_at(pos).into_iter().collect();
                            self.item_verts(&items)
                        }
                    };
                }
                let insts = Parts::of(&items).insts;
                if !ids.is_empty() || !insts.is_empty() {
                    let grab = Grab { verts: ids, items, insts };
                    self.op = Some(Op::Move { base: self.doc.clone(), grab, from: s.p, d: DVec3::ZERO });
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
                } else {
                    self.hint_locked(pos);
                }
            }
            Tool::Erase => {
                self.op = Some(Op::Erase { base: self.doc.clone() });
                self.rub(pos);
            }
            Tool::Select => self.op = Some(Op::Band { from: pos }),
            Tool::Orbit | Tool::Pan => {}
        }
    }
    /// Explains why a tool did nothing on a closed group.
    fn hint_locked(&mut self, pos: Pos2) {
        if matches!(self.surface_at(pos), Some(Item::Inst(_))) {
            self.note = self.t("Bu bir grup: içini düzenlemek için Seç aracıyla çift tıkla", "This is a group: double-click it with Select to edit inside").into();
        }
    }
    fn rub(&mut self, pos: Pos2) {
        let hit = self.edge_at(pos).filter(|i| *i != Item::Outside);
        if let Some(i) = hit {
            let p = Parts::of([&i]);
            self.doc.model.erase_edges(&p.edges);
            self.doc.remove_insts(&p.insts);
            self.sel.clear();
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
                    && (base.insts.len(), base.model.edges().count())
                        != (self.doc.insts.len(), self.doc.model.edges().count())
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
        if clicks == 1 && !extend && hit.is_none() && self.doc.depth() > 0 {
            // Clicking outside closes the group.
            self.exit();
            return;
        }
        if clicks >= 2 {
            if let (2, Some(Item::Inst(i))) = (clicks, hit) {
                self.open_group(i);
            } else if let Some(i) = hit {
                self.sel.insert(i);
                if clicks == 2 {
                    match i {
                        Item::Face(f) => self.sel.extend(self.doc.model.edges_of_face(f).into_iter().map(Item::Edge)),
                        Item::Edge(e) => {
                            self.sel.extend(self.doc.model.edge_faces().remove(&e).unwrap_or_default().into_iter().map(Item::Face))
                        }
                        Item::Inst(_) | Item::Outside => {}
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
        let v = self.doc.model.connected(&self.item_verts(&self.sel));
        self.sel.extend(self.doc.model.edges().filter(|(_, e)| v.contains(&e.a)).map(|(i, _)| Item::Edge(i)));
        self.sel.extend(self.doc.model.faces().filter(|(_, f)| v.contains(&f.loops[0][0])).map(|(i, _)| Item::Face(i)));
        self.stale = true;
    }
    fn select_all(&mut self) {
        self.sel = self.doc.model.edges().map(|x| Item::Edge(x.0)).chain(self.doc.model.faces().map(|x| Item::Face(x.0))).collect();
        self.sel.extend((0..self.doc.insts.len() as u32).map(Item::Inst));
        self.stale = true;
    }
    /// Left to right selects what is enclosed, right to left what is touched.
    fn band_select(&mut self, a: Pos2, b: Pos2, mods: Modifiers) {
        let r = Rect::from_two_pos(a, b);
        let window = b.x > a.x;
        if !(mods.shift || mods.command) {
            self.sel.clear();
        }
        let hit = |a: DVec3, b: DVec3| {
            let s = self.camera.project_seg(a, b, self.rect);
            s.is_some_and(|[p, q]| if window { r.contains(p) && r.contains(q) } else { touches(r, p, q) })
        };
        let m = &self.doc.model;
        let edges: HashSet<u32> = m.edges().filter(|(_, e)| hit(m.v(e.a), m.v(e.b))).map(|x| x.0).collect();
        // An instance counts like a face: all of its edges, or any.
        let mut insts: HashMap<u32, bool> = HashMap::new();
        for (item, a, b, _) in &self.rest.edges {
            if let Item::Inst(i) = item {
                let h = hit(*a, *b);
                insts.entry(*i).and_modify(|x| *x = if window { *x && h } else { *x || h }).or_insert(h);
            }
        }
        let faces: Vec<u32> = self
            .doc
            .model
            .faces()
            .map(|x| x.0)
            .filter(|&f| {
                let mut es = self.doc.model.edges_of_face(f).into_iter();
                if window { es.all(|e| edges.contains(&e)) } else { es.any(|e| edges.contains(&e)) }
            })
            .collect();
        self.sel.extend(edges.into_iter().map(Item::Edge));
        self.sel.extend(insts.into_iter().filter(|x| x.1).map(|x| Item::Inst(x.0)));
        self.sel.extend(faces.into_iter().map(Item::Face));
        self.stale = true;
    }
    fn delete(&mut self) {
        self.cancel();
        let p = Parts::of(&std::mem::take(&mut self.sel));
        if p.faces.is_empty() && p.edges.is_empty() && p.insts.is_empty() {
            return;
        }
        self.edit_doc(|d| {
            d.model.erase_faces(p.faces);
            d.model.erase_edges(&p.edges);
            d.remove_insts(&p.insts);
        });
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
        if hit(cmd | Modifiers::SHIFT, Key::G) {
            self.explode();
        } else if hit(cmd, Key::G) {
            self.make_group(false);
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
            if self.op.is_none() && self.typed.is_empty() {
                if !self.sel.is_empty() {
                    self.sel.clear();
                    self.stale = true;
                } else {
                    self.exit();
                }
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
        // Ctrl on its own switches between moving and copying.
        let down = ctx.input(|i| i.modifiers.command);
        if down && !std::mem::replace(&mut self.cmd_down, down) && self.tool == Tool::Move {
            self.toggle_copy();
        }
        self.cmd_down = down;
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
            } else if c == 'g' {
                self.make_group(true);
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
        let mut scene = Scene::build(&self.doc.model, &DAffine3::IDENTITY, &self.sel, self.rev);
        let picked: Vec<usize> = Parts::of(&self.sel).insts.iter().map(|&i| i as usize).collect();
        picked.iter().flat_map(|&i| self.doc.inst_box(i)).for_each(|(a, b)| scene.highlight(a, b));
        self.volume = if let ([i], 1) = (&picked[..], self.sel.len()) {
            self.doc.inst_volume(*i)
        } else {
            self.doc.model.volume()
        };
        self.scene = Arc::new(scene);
        if self.stale_rest {
            let mut rest = Scene::new(self.rev);
            let none = HashSet::new();
            let inv = self.doc.xf().inverse();
            self.doc.visit_rest(&mut |m, xf, place| {
                let owner = match place {
                    Place::Inst(i) => Item::Inst(i as u32),
                    Place::Outside => Item::Outside,
                };
                rest.add(m, &(inv * xf), Some(owner), &none);
            });
            self.rest = Arc::new(rest);
        }
        self.stale = false;
        self.stale_rest = false;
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
            (self.press, self.held) = (pos, true);
            self.click(pos, snap);
        } else if released && std::mem::take(&mut self.held) {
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
        if let Some((a, b)) = self.bounds() {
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
        let (scene, rest, renderer) = (self.scene.clone(), self.rest.clone(), self.renderer.clone());
        p.add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut r) = renderer.lock() {
                    r.paint(painter.gl(), [&scene, &rest], &view, info.pixels_per_point);
                }
            })),
        });
        if inside || self.op.is_some() {
            self.overlay(&p, pos, &snap);
        }
        if self.doc.depth() > 0 {
            let trail = [&[self.t("Model", "Model")][..], &self.doc.trail()].concat().join("  ›  ");
            let text = format!("{trail}   —   {}", self.t("çıkmak için Esc ya da boşluğa tıkla", "Esc or click outside to leave"));
            label(&p, rect.left_top() + vec2(14.0, 10.0), &text);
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
        for (_, t) in self.scene.pick.iter().filter(|t| t.0 == Item::Face(id)) {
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
                let e = self.doc.model.edge(e).unwrap();
                self.seg(p, self.doc.model.v(e.a), self.doc.model.v(e.b), Stroke::new(3.0, Color32::from_rgb(70, 140, 255)));
            }
            Item::Inst(i) => {
                for (a, b) in self.doc.inst_box(i as usize) {
                    self.seg(p, a, b, Stroke::new(1.5, Color32::from_rgb(70, 140, 255)));
                }
            }
            Item::Outside => {}
        }
    }

    fn draw_ghost(&self, p: &egui::Painter, at: DVec3) {
        for (a, b) in &self.ghost {
            self.seg(p, *a + at, *b + at, Stroke::new(1.2, Color32::from_rgb(40, 110, 230)));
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
                self.draw_ghost(p, *d);
                let plus = if self.copy { "+ " } else { "" };
                tip(&format!("{plus}{}", u.fmt(d.length())));
            }
            Some(Op::Band { from }) => {
                let r = Rect::from_two_pos(*from, pos);
                let c = if pos.x > from.x { Color32::from_rgb(40, 110, 230) } else { Color32::from_rgb(40, 150, 80) };
                p.rect(r, 0.0, c.gamma_multiply(0.10), Stroke::new(1.0, c), egui::StrokeKind::Middle);
            }
            Some(Op::Place { def }) => {
                self.draw_ghost(p, s.p);
                tip(self.doc.name(*def));
            }
            Some(Op::Erase { .. }) => {}
            None => match self.tool {
                Tool::Select => self.item_at(pos).into_iter().for_each(|i| self.tint_item(p, i)),
                Tool::Move if self.sel.is_empty() && s.kind != Kind::End => {
                    self.item_at(pos).into_iter().for_each(|i| self.tint_item(p, i));
                    mark = false;
                }
                Tool::Erase => self.edge_at(pos).into_iter().for_each(|i| self.tint_item(p, i)),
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
        let insts: Vec<u32> = Parts::of(&self.sel).insts.into_iter().collect();
        if let ([i], 1) = (&insts[..], self.sel.len())
            && ui.button(self.t("İçini düzenle", "Edit inside")).clicked()
        {
            self.open_group(*i);
            ui.close();
        }
        self.group_items(ui);
        ui.separator();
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

    fn group_items(&mut self, ui: &mut egui::Ui) {
        let p = Parts::of(&self.sel);
        let shared = p.insts.iter().any(|&i| self.doc.count(self.doc.insts[i as usize].def) > 1);
        let (has, inst) = (!self.sel.is_empty(), !p.insts.is_empty());
        for (on, tr, en, key, act) in [
            (has, "Grup yap", "Make group", "Ctrl+G", 0),
            (has, "Bileşen yap", "Make component", "G", 1),
            (inst, "Dağıt", "Explode", "Ctrl+Shift+G", 2),
            (inst && shared, "Bağımsız yap", "Make unique", "", 3),
        ] {
            if ui.add_enabled(on, egui::Button::new(self.t(tr, en)).shortcut_text(key)).clicked() {
                ui.close();
                match act {
                    0 => self.make_group(false),
                    1 => self.make_group(true),
                    2 => self.explode(),
                    _ => self.make_unique(),
                }
            }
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
                let full = !self.doc.is_empty();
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
            ui.menu_button(self.t("Grup", "Group"), |ui| self.group_items(ui));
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
                    area += self.doc.model.face(f).map_or(0.0, |f| self.doc.model.area(f));
                    nf += 1;
                }
                Item::Edge(e) => {
                    len += self.doc.model.edge(e).map_or(0.0, |e| self.doc.model.v(e.a).distance(self.doc.model.v(e.b)));
                    ne += 1;
                }
                Item::Inst(_) | Item::Outside => {}
            }
        }
        self.instance_info(ui);
        if self.sel.is_empty() {
            ui.weak(self.t("Seçim yok", "Nothing selected"));
        }
        if nf > 0 {
            ui.label(format!("{nf} {}: {area:.3} m²", self.t("yüzey", "faces")));
        }
        if ne > 0 {
            ui.label(format!("{ne} {}: {}", self.t("kenar", "edges"), u.fmt(len)));
        }
        if let Some((a, b)) = self.bounds() {
            let d = b - a;
            ui.add_space(6.0);
            ui.label(self.t("Model boyutu", "Model size"));
            ui.label(format!("X {}\nY {}\nZ {}", u.fmt(d.x), u.fmt(d.y), u.fmt(d.z)));
            if let Some(v) = self.volume {
                ui.label(format!("{}: {v:.3} m³", self.t("Hacim", "Volume")));
            }
        }
        self.component_list(ui);
    }

    fn instance_info(&mut self, ui: &mut egui::Ui) {
        let insts: Vec<u32> = Parts::of(&self.sel).insts.into_iter().collect();
        match insts[..] {
            [] => {}
            [i] => {
                let def = self.doc.insts[i as usize].def;
                let mut name = self.doc.name(def).to_owned();
                let kind = if self.doc.is_component(def) { self.t("Bileşen", "Component") } else { self.t("Grup", "Group") };
                ui.label(kind);
                if ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() {
                    self.doc.rename(def, name);
                    self.dirty = true;
                }
                let n = self.doc.count(def);
                if n > 1 {
                    ui.label(format!("{n} {}", self.t("kopya", "copies")));
                }
            }
            _ => {
                ui.label(format!("{} {}", insts.len(), self.t("grup/bileşen", "groups/components")));
            }
        }
    }

    fn component_list(&mut self, ui: &mut egui::Ui) {
        let list = self.doc.components();
        if list.is_empty() {
            return;
        }
        ui.separator();
        ui.strong(self.t("Bileşenler", "Components"));
        let mut pick = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (def, n) in list {
                let text = format!("{}  ×{n}", self.doc.name(def));
                let b = ui.add_enabled(self.doc.can_place(def), egui::Button::new(text).truncate());
                if b.on_hover_text(self.t("Yeni kopya yerleştir", "Place another copy")).clicked() {
                    pick = Some(def);
                }
            }
        });
        if let Some(d) = pick {
            self.place(d);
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
            (Tool::Move, Some(Op::Place { .. })) => self.t("Yerleştirilecek noktayı tıkla · Esc: vazgeç", "Click where to put it · Esc: cancel").into(),
            (Tool::Move, _) => self.t("Hedefi tıkla ya da mesafe yaz + Enter · Ctrl: kopyala · Ok tuşları: eksene kilitle", "Click the target or type a distance + Enter · Ctrl: copy · Arrows: lock axis").into(),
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
                        ("Ctrl+G", "Grup yap", "Make group"),
                        ("G", "Bileşen yap", "Make component"),
                        ("Ctrl+Shift+G", "Grubu dağıt", "Explode group"),
                        ("Ctrl", "Taşırken kopyala", "Copy while moving"),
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

fn model_edges(m: &Model, xf: &DAffine3) -> Vec<(DVec3, DVec3)> {
    let at = |v| xf.transform_point3(m.v(v));
    m.edges().filter(|(_, e)| !e.soft).map(|(_, e)| (at(e.a), at(e.b))).collect()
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
        time("build scene", &mut || scene = Scene::build(&m, &DAffine3::IDENTITY, &HashSet::new(), 1));
        let ray = Ray { o: DVec3::new(60.5, 60.5, 50.0), d: -DVec3::Z };
        let mut hit = None;
        time("pick", &mut || hit = scene.raycast(&ray, |_| false));
        time("undo snapshot", &mut || drop(std::hint::black_box(m.clone())));
        time("push/pull", &mut || { m.push_pull(match hit.unwrap().item { Item::Face(f) => f, _ => unreachable!() }, 1.0); });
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
