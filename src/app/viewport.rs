//! The 3D view: scene upkeep, event routing and everything painted over the model.

use super::selection::Parts;
use super::tools::Pointer;
use super::{App, ui};
use crate::doc::{Look, Place};
use crate::gl::{Casting, Sunlight, View};
use crate::icons::Icon;
use crate::render::follow::Follow;
use crate::render::{Item, Scene};
use crate::section::clip_seg;
use eframe::egui::{self, Color32, Event, Painter, Pos2, Rect, Sense, Stroke, vec2};
use eframe::egui_glow;
use glam::{DMat4, DVec3, Mat4, Vec4};
use std::collections::HashSet;
use std::sync::Arc;

impl App {
    /// Brings the scenes, on which picking and drawing are based, up to date.
    pub fn rebuild(&mut self) {
        self.rev += 1;
        let xf = self.doc.xf();
        let (show_hidden, outlines) = (self.show_hidden, self.look.style.profiles);
        let look = Look { hidden: false, ..self.doc.look() };
        let mut scene = Scene::new(self.rev);
        (scene.outlines, scene.show_hidden, scene.look) = (outlines, show_hidden, look);
        scene.materials = self.doc.materials.clone();
        (scene.off, scene.tag_colors) = (self.doc.tags.off(), self.tag_colors());
        scene.sections = self.look.sections;
        scene.add(&self.doc.model, &xf, None, &self.sel);
        self.units.take();
        for &i in &Parts::of(&self.sel).insts {
            let locked = self.doc.insts.get(i as usize).is_some_and(|i| i.locked);
            for (a, b) in self.doc.inst_box(i as usize) {
                scene.highlight(xf.transform_point3(a), xf.transform_point3(b), locked);
            }
        }
        let volume = match self.sole_inst() {
            Some(i) => self.doc.inst_volume(i as usize),
            None => self.doc.model.volume(),
        };
        self.show_notes(&mut scene, true);
        self.volume = volume.map(|v| self.frame().volume(v));
        if self.look.sections.planes {
            for s in self.doc.planes(show_hidden).into_iter().filter(|s| s.item != Item::Outside) {
                let selected = self.sel.contains(&s.item);
                scene.show_plane(s, selected);
            }
        }
        self.scene = Arc::new(scene);
        if self.stale_rest {
            let mut rest = Scene::new(self.rev);
            (rest.outlines, rest.show_hidden, rest.sections) = (outlines, show_hidden, self.look.sections);
            rest.materials = self.doc.materials.clone();
            (rest.off, rest.tag_colors) = (self.doc.tags.off(), self.tag_colors());
            let mut rest = Follow::new(std::mem::take(&mut self.rest), rest);
            self.doc.visit_rest(&mut |m, xf, place, look| {
                if look.hidden && !show_hidden || look.off || self.hide_rest && matches!(place, Place::Outside) {
                    return;
                }
                let owner = match place {
                    Place::Inst(i) => Item::Inst(i as u32),
                    Place::Outside => Item::Outside,
                };
                rest.add(m, xf, owner, look, self.sel.contains(&owner));
            });
            let mut rest = rest.finish();
            self.show_notes(&mut rest, false);
            if self.look.sections.planes {
                for s in self.doc.planes(show_hidden).into_iter().filter(|s| s.item == Item::Outside) {
                    rest.show_plane(s, false);
                }
            }
            self.rest = Arc::new(rest);
        }
        self.stale = false;
        self.stale_rest = false;
        self.steady();
    }

    pub fn viewport(&mut self, ui: &mut egui::Ui) {
        let (id, rect) = ui.allocate_space(ui.available_size());
        // The last few points belong to the side panel's edge, which can be dragged.
        let r = ui.interact(rect.with_max_x(rect.max.x - 4.0), id, Sense::click_and_drag());
        // The first frame, after a file given on the command line was loaded blindly.
        let first = self.rect.width() <= 1.0;
        self.rect = rect;
        if (self.scene.outlines, self.scene.sections) != (self.look.style.profiles, self.look.sections) {
            (self.stale, self.stale_rest) = (true, true);
        }
        if self.stale {
            self.rebuild();
        }
        if first && self.doc.last_view.is_none() && self.bounds().is_some() {
            self.fit();
        }
        self.navigate(ui, &r);
        self.pick_for_menu(&r);

        let ctx = ui.ctx().clone();
        self.advance_play(&ctx);
        self.advance_view(&ctx);
        let blocked = self.modal() || self.writing.is_some();
        let (pos, mods) = ui.input(|i| (i.pointer.latest_pos().unwrap_or(rect.center()), i.modifiers));
        // Inference costs time on large models and means nothing while the view turns.
        let moving = self.nav.dragging || self.flying();
        // What is pressed or typed on the way acts on what is seen right then, though.
        let acting = ui.input(|i| i.events.iter().any(|e| !matches!(e, Event::PointerMoved(_) | Event::MouseMoved(_))));
        let mut e = match self.nav.held.filter(|_| moving && !acting) {
            Some(snap) => Pointer { pos, snap, mods, clicks: 1, dragged: false },
            None => self.pointer(pos, mods),
        };
        self.nav.held = Some(e.snap);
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
        if inside && !moving && let Some(wait) = self.notice(&e, ctx.input(|i| i.time)) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        if (inside || r.dragged()) && moved && !moving {
            self.pointer_moved(&e);
        }
        if pressed && inside {
            self.pointer_down(&e);
        } else if released {
            self.pointer_up(e, if r.triple_clicked() { 3 } else if r.double_clicked() { 2 } else { 1 });
        }
        if self.with_tool(|t, app| t.tick(app, &e, ctx.input(|i| i.stable_dt) as f64)) {
            ctx.request_repaint();
            self.steady();
        }
        if !self.tool().busy() {
            r.context_menu(|ui| self.context_menu(ui));
        }
        if self.stale {
            self.rebuild();
        }

        let p = ui.painter_at(rect);
        self.paint_model(&p, ctx.pixels_per_point());
        self.paint_signs(&p, moving);
        self.draw_symbols(&p);
        self.draw_faults(&p);
        self.take_shot(&p, &ctx);
        if (inside && !moving) || self.tool().busy() {
            let before = self.reading.borrow().clone();
            self.tool().overlay(self, &p, &e);
            // The box for it is drawn already.
            if *self.reading.borrow() != before {
                ctx.request_repaint();
            }
        }
        self.tool().annotate(self, &p);
        if self.doc.depth() > 0 {
            let trail = [&[self.t("Model", "Model")][..], &self.doc.trail()].concat().join("  ›  ");
            let text = format!("{trail}   —   {}", self.t("çıkmak için Esc ya da boşluğa tıkla", "Esc or click outside to leave"));
            self.label(&p, rect.left_top() + vec2(14.0, 10.0), &text);
        }
        if inside {
            ctx.set_cursor_icon(self.tool().cursor());
            self.sign_cursor(&p, e.pos);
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
        let (view, scene, rest) = (self.gl_view(scale), self.scene.clone(), self.rest.clone());
        p.add(egui::PaintCallback {
            rect: self.rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut r) = renderer.lock() {
                    let v = info.viewport_in_pixels();
                    let area = [v.left_px, v.from_bottom_px, v.width_px, v.height_px];
                    r.paint(painter.gl(), [&scene, &rest], &view, info.pixels_per_point, painter.intermediate_fbo(), area);
                }
            })),
        });
    }

    /// Everything the renderer needs to know about the camera and the look.
    pub fn gl_view(&self, scale: f32) -> View {
        self.gl_view_in(self.rect, scale)
    }
    /// The same for a picture of another size.
    pub fn gl_view_in(&self, rect: Rect, scale: f32) -> View {
        let (c, guides, bounds) = (&self.camera, self.frame().guides(), self.bounds());
        let (near, far) = c.depth_range(bounds);
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let mvp = c.matrix(aspect, near, far);
        let (f, r, u) = (c.forward(), c.right(), c.up());
        let rays = if c.parallel() {
            [f, DVec3::ZERO, DVec3::ZERO]
        } else {
            [f + r * c.shift.x + u * c.shift.y, r * c.half() * aspect, u * c.half()]
        };
        let (lo, hi) = bounds.unwrap_or_default();
        let (mid, rad) = (c.depth((lo + hi) * 0.5), lo.distance(hi) * 0.5);
        let nearest = if c.parallel() { mid - rad } else { (mid - rad).max(0.0) };
        let extent = [nearest as f32, (mid + rad).max(nearest + 0.1) as f32];
        let look = &self.look;
        let fog = look.fog.on.then(|| {
            let at = |t: f32| extent[0] + (extent[1] - extent[0]) * t;
            let start = at(look.fog.start);
            // A sudden wall of fog would flicker.
            ([start, at(look.fog.end).max(start + (extent[1] - extent[0]) * 0.01)], look.fog.color.unwrap_or(look.style.background))
        });
        let sh = &look.shadows;
        let sun = (sh.on || sh.sun_shading).then(|| {
            let dir = sh.direction();
            let casting = bounds.filter(|_| sh.on && (sh.on_faces || sh.on_ground));
            Sunlight {
                dir: dir.as_vec3(),
                // At night there is only what the dark setting gives.
                light: if dir.z > 0.0 { sh.light } else { 0.0 },
                dark: sh.dark,
                shadows: casting.and_then(|b| Casting::new(b, dir, sh.on_faces, sh.on_ground)),
            }
        });
        let eye: Vec4 = if c.parallel() { (-f).extend(0.0).as_vec4() } else { c.eye.extend(1.0).as_vec4() };
        View {
            mvp: mvp.as_mat4(),
            guides: (mvp * DMat4::from(guides)).as_mat4(),
            eye,
            axes_along: Mat4::from_mat3(guides.matrix3.as_mat3()),
            depth: f.extend(-f.dot(c.eye)).as_vec4(),
            rays: rays.map(|v| v.as_vec3()),
            light: (-f + r * -0.4 + u * 0.6).normalize().as_vec3(),
            size: [rect.width() * scale, rect.height() * scale],
            pull: c.depth_pull(near, far, (rect.height() * scale) as f64, 2.0),
            extent,
            grid: self.grid,
            axes: self.axes,
            lines: true,
            backdrop: true,
            style: look.style,
            fog,
            sun,
        }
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
                    let (f, m) = (self.frame(), &self.doc.model);
                    let cuts = if self.scene.sections.cuts { &self.scene.look.cuts[..] } else { &[] };
                    if let Some((a, b)) = clip_seg(f.world(m.v(e.a)), f.world(m.v(e.b)), cuts) {
                        self.seg(p, f.local(a), f.local(b), Stroke::new(3.0, blue));
                    }
                }
            }
            Item::Inst(i) => {
                for (a, b) in self.doc.inst_box(i as usize) {
                    self.seg(p, a, b, Stroke::new(1.5, blue));
                }
            }
            Item::Note(i) => self.tint_note(p, i, blue),
            Item::Section(i) => self.tint_section(p, i, blue),
            Item::Outside => {}
        }
    }
    /// The picture of the tool beside a cross that looks the same for all of them.
    fn sign_cursor(&self, p: &Painter, at: Pos2) {
        if self.tool().cursor() == egui::CursorIcon::Crosshair {
            let r = Rect::from_center_size(at + vec2(18.0, -18.0), vec2(18.0, 18.0));
            p.circle_filled(r.center(), 12.0, Color32::from_white_alpha(170));
            (self.tools[self.active].0.icon)(&Icon::new(p, r, Color32::from_rgb(45, 52, 64)));
        }
    }
    /// A measurement next to the pointer, and in its box.
    pub fn measured(&self, p: &Painter, e: &Pointer, text: &str) {
        self.reading.replace(text.into());
        self.tip(p, e, text);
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
