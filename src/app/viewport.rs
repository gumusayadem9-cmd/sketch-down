//! The 3D view: scene upkeep, event routing and everything painted over the model.

use super::selection::Parts;
use super::tools::Pointer;
use super::{App, ui};
use crate::camera::Camera;
use crate::doc::{Look, Place};
use crate::geom::Plane;
use crate::render::{Item, Scene, View};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, Stroke, vec2};
use eframe::egui_glow;
use glam::{DMat4, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

impl App {
    /// Brings the scenes, on which picking and drawing are based, up to date.
    pub fn rebuild(&mut self) {
        self.rev += 1;
        let xf = self.doc.xf();
        let show_hidden = self.show_hidden;
        let mut scene = Scene::new(self.rev);
        (scene.show_hidden, scene.look) = (show_hidden, Look { hidden: false, ..self.doc.look() });
        scene.add(&self.doc.model, &xf, None, &self.sel);
        self.units.take();
        for &i in &Parts::of(&self.sel).insts {
            for (a, b) in self.doc.inst_box(i as usize) {
                scene.highlight(xf.transform_point3(a), xf.transform_point3(b));
            }
        }
        let volume = match self.sole_inst() {
            Some(i) => self.doc.inst_volume(i as usize),
            None => self.doc.model.volume(),
        };
        self.volume = volume.map(|v| self.frame().volume(v));
        self.scene = Arc::new(scene);
        if self.stale_rest {
            let mut rest = Scene::new(self.rev);
            rest.show_hidden = show_hidden;
            let none = HashSet::new();
            self.doc.visit_rest(&mut |m, xf, place, look| {
                if look.hidden && !show_hidden {
                    return;
                }
                rest.look = look;
                let owner = match place {
                    Place::Inst(i) => Item::Inst(i as u32),
                    Place::Outside => Item::Outside,
                };
                rest.add(m, &xf, Some(owner), &none);
            });
            self.rest = Arc::new(rest);
        }
        self.stale = false;
        self.stale_rest = false;
    }

    pub fn fit(&mut self) {
        if self.stale || self.stale_rest {
            self.rebuild();
        }
        match self.bounds() {
            Some((a, b)) => self.camera.fit(a, b),
            None => self.camera = Camera::default(),
        }
    }
    pub fn view(&mut self, yaw: f64, pitch: f64) {
        (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
        self.fit();
        if self.bounds().is_none() {
            (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
            self.camera.fit(DVec3::splat(-2.0), DVec3::splat(3.0));
        }
    }

    pub fn viewport(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.rect = rect;
        if self.stale {
            self.rebuild();
        }
        self.navigate(ui, &r);
        self.pick_for_menu(&r);

        let ctx = ui.ctx().clone();
        let blocked = self.pending.is_some() || self.help;
        let (pos, mods) = ui.input(|i| (i.pointer.latest_pos().unwrap_or(rect.center()), i.modifiers));
        let mut e = self.pointer(pos, mods);
        if !blocked && !ctx.egui_wants_keyboard_input() {
            let state = |a: &Self| (a.active, a.lock, a.infer.down(), a.infer.lines, a.tool().busy());
            let before = state(self);
            self.keys(&ctx, &e);
            if self.hold(mods.shift, &e) || before != state(self) || self.stale {
                if self.stale {
                    self.rebuild();
                }
                e = self.pointer(pos, mods);
            }
        }
        let inside = r.contains_pointer() && !blocked;
        let (pressed, released, moved) = ui.input(|i| {
            (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.delta() != egui::Vec2::ZERO)
        });
        if inside && let Some(wait) = self.notice(&e, ctx.input(|i| i.time)) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        if (inside || r.dragged()) && moved {
            self.pointer_moved(&e);
        }
        if pressed && inside {
            self.pointer_down(&e);
        } else if released {
            self.pointer_up(e, if r.triple_clicked() { 3 } else if r.double_clicked() { 2 } else { 1 });
        }
        if !self.tool().busy() {
            r.context_menu(|ui| self.context_menu(ui));
        }
        if self.stale {
            self.rebuild();
        }

        let p = ui.painter_at(rect);
        sky(&p, rect);
        self.paint_model(&p, ctx.pixels_per_point());
        if inside || self.tool().busy() {
            self.tool().overlay(self, &p, &e);
        }
        self.tool().annotate(self, &p);
        if self.doc.depth() > 0 {
            let trail = [&[self.t("Model", "Model")][..], &self.doc.trail()].concat().join("  ›  ");
            let text = format!("{trail}   —   {}", self.t("çıkmak için Esc ya da boşluğa tıkla", "Esc or click outside to leave"));
            self.label(&p, rect.left_top() + vec2(14.0, 10.0), &text);
        }
        if inside {
            ctx.set_cursor_icon(self.tool().cursor());
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui) {
        if self.sel.is_empty() {
            ui.weak(self.t("Önce bir şey seç", "Select something first"));
        }
        ui::menu::entries(self, ui, super::commands::CONTEXT);
    }

    fn paint_model(&self, p: &Painter, scale: f32) {
        let Some(renderer) = self.renderer.clone() else { return };
        let (c, rect, guides) = (&self.camera, self.rect, self.frame().guides());
        let (mut near, mut far) = (0.05, 200.0f64);
        if let Some((a, b)) = self.bounds() {
            let (mid, rad) = ((a + b) * 0.5, a.distance(b) * 0.5);
            let d = c.eye.distance(mid);
            let grid = Plane::new(guides.translation, guides.matrix3.x_axis.cross(guides.matrix3.y_axis));
            near = ((d - rad) * 0.5).clamp(0.005, 1.0).min(grid.dist(c.eye).abs().max(0.1) * 0.5);
            far = far.max((d + rad) * 1.1);
        }
        let mvp = c.matrix((rect.width() / rect.height().max(1.0)) as f64, near, far);
        let view = View {
            mvp: mvp.as_mat4(),
            guides: (mvp * DMat4::from(guides)).as_mat4(),
            light: (-c.forward() + c.right() * -0.4 + c.up() * 0.6).normalize().as_vec3(),
            size: [rect.width() * scale, rect.height() * scale],
            grid: self.grid,
            pull: Camera::depth_pull(near, far, (rect.height() * scale) as f64, 2.0),
        };
        let (scene, rest) = (self.scene.clone(), self.rest.clone());
        p.add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut r) = renderer.lock() {
                    r.paint(painter.gl(), [&scene, &rest], &view, info.pixels_per_point);
                }
            })),
        });
    }

    // ---- drawing helpers for the tools; points are active ones ------------------------

    pub fn seg(&self, p: &Painter, a: DVec3, b: DVec3, s: Stroke) {
        let f = self.frame();
        if let Some(q) = self.camera.project_seg(f.world(a), f.world(b), self.rect) {
            p.line_segment(q, s);
        }
    }
    pub fn tint_face(&self, p: &Painter, id: u32, c: Color32) {
        self.tint_all(p, &HashSet::from([Item::Face(id)]), c);
    }
    /// Colours faces and closed groups.
    pub fn tint_all(&self, p: &Painter, items: &HashSet<Item>, c: Color32) {
        let mut mesh = egui::Mesh::default();
        for (_, t) in self.scene.pick.iter().chain(&self.rest.pick).filter(|t| items.contains(&t.0)) {
            let q = t.map(|v| self.camera.project(v, self.rect));
            if let [Some(a), Some(b), Some(d)] = q {
                let i = mesh.vertices.len() as u32;
                [a, b, d].into_iter().for_each(|v| mesh.colored_vertex(v, c));
                mesh.add_triangle(i, i + 1, i + 2);
            }
        }
        p.add(mesh);
    }
    /// Highlights a whole entity.
    pub fn tint_unit(&self, p: &Painter, items: &HashSet<Item>) {
        let faces: HashSet<Item> = items.iter().copied().filter(|i| matches!(i, Item::Face(_))).collect();
        if !faces.is_empty() {
            self.tint_all(p, &faces, Color32::from_rgba_unmultiplied(40, 120, 255, 45));
        }
        let m = &self.doc.model;
        // A surface's seams stay as invisible as they are.
        let seam = |i: &Item| matches!(i, Item::Edge(e) if !faces.is_empty() && m.edge(*e).is_some_and(|e| e.soft));
        for i in items.iter().filter(|i| !faces.contains(i) && !seam(i)) {
            self.tint_item(p, *i);
        }
    }
    /// Highlights what a click would act on.
    pub fn tint_item(&self, p: &Painter, i: Item) {
        let blue = Color32::from_rgb(70, 140, 255);
        match i {
            Item::Face(f) => self.tint_face(p, f, Color32::from_rgba_unmultiplied(40, 120, 255, 45)),
            Item::Edge(e) => {
                if let Some(e) = self.doc.model.edge(e) {
                    self.seg(p, self.doc.model.v(e.a), self.doc.model.v(e.b), Stroke::new(3.0, blue));
                }
            }
            Item::Inst(i) => {
                for (a, b) in self.doc.inst_box(i as usize) {
                    self.seg(p, a, b, Stroke::new(1.5, blue));
                }
            }
            Item::Outside => {}
        }
    }
    /// Text next to the pointer.
    pub fn tip(&self, p: &Painter, e: &Pointer, text: &str) {
        self.label(p, e.pos + vec2(20.0, 26.0), text);
    }
    pub fn label(&self, p: &Painter, at: Pos2, text: &str) {
        if text.is_empty() {
            return;
        }
        let g = p.layout_no_wrap(text.into(), egui::FontId::proportional(13.0), Color32::WHITE);
        let r = Rect::from_min_size(at, g.size()).expand2(vec2(6.0, 3.0));
        p.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(30, 34, 42, 215));
        p.galley(at, g, Color32::WHITE);
    }
}

fn sky(p: &Painter, rect: Rect) {
    let mut bg = egui::Mesh::default();
    let (top, low) = (Color32::from_rgb(214, 226, 238), Color32::from_rgb(246, 247, 246));
    for (q, c) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), low), (rect.left_bottom(), low)] {
        bg.colored_vertex(q, c);
    }
    bg.add_triangle(0, 1, 2);
    bg.add_triangle(0, 2, 3);
    p.add(bg);
}
