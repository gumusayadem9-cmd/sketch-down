//! Geometry and instances held by a tool that moves, turns or scales them.

use super::App;
use super::selection::Parts;
use super::snap::Kind;
use super::tools::Pointer;
use crate::doc::{Doc, Inst};
use crate::model::Model;
use crate::render::Item;
use eframe::egui::{Color32, Painter, Stroke};
use glam::{DAffine3, DVec3};
use std::collections::HashSet;

/// The document always shows the held things under the current transform; `finish`
/// keeps that and `abandon` puts everything back.
pub struct Grab {
    base: Doc,
    items: HashSet<Item>,
    pub verts: HashSet<u32>,
    pub insts: HashSet<u32>,
    xf: DAffine3,
    /// Leaves the originals behind.
    copy: bool,
    /// Edges of what is being copied, where it started.
    ghost: Vec<(DVec3, DVec3)>,
}

impl Grab {
    /// Takes the selection, or the corner, edge, face or instance under the pointer.
    pub fn under(app: &App, e: &Pointer) -> Option<Self> {
        let mut items = app.sel.clone();
        let mut verts = app.item_verts(&items);
        if items.is_empty() {
            let corner = app.doc.model.verts().find(|(_, p)| e.snap.kind == Kind::End && p.distance(e.snap.p) < 1e-6);
            if let Some((v, _)) = corner {
                verts = HashSet::from([v]);
            } else {
                items = app.item_at(e.pos).into_iter().collect();
                verts = app.item_verts(&items);
            }
        }
        let insts = Parts::of(&items).insts;
        if verts.is_empty() && insts.is_empty() {
            return None;
        }
        Some(Self { base: app.doc.clone(), items, verts, insts, xf: DAffine3::IDENTITY, copy: false, ghost: vec![] })
    }
    pub fn xf(&self) -> DAffine3 {
        self.xf
    }
    pub fn copying(&self) -> bool {
        self.copy
    }
    /// Applies a transform, in active coordinates, to where everything started.
    pub fn set(&mut self, app: &mut App, xf: DAffine3) {
        if !xf.abs_diff_eq(self.xf, 1e-9) {
            self.xf = xf;
            self.apply(app);
        }
    }
    fn apply(&self, app: &mut App) {
        app.doc = self.base.clone();
        // Geometry follows only where the instances can, so they never part.
        if !self.copy && app.doc.transform_insts(&self.insts, &self.xf) {
            app.doc.model.transform(&self.verts, &self.xf);
        }
        app.touch_model();
        app.stale_rest |= !self.insts.is_empty();
    }
    pub fn toggle_copy(&mut self, app: &mut App) {
        // A lone corner cannot be copied.
        if self.items.is_empty() {
            return;
        }
        self.copy = !self.copy;
        if self.copy && self.ghost.is_empty() {
            self.ghost = model_edges(&self.held_model(), &DAffine3::IDENTITY);
            let held = self.insts.iter().filter_map(|&i| self.base.insts.get(i as usize));
            self.ghost.extend(held.flat_map(|i| inst_edges(&self.base, i)));
        }
        self.apply(app);
    }
    fn held_model(&self) -> Model {
        let p = Parts::of(&self.items);
        self.base.model.extract(&p.faces, &p.edges)
    }
    /// Accepts the current transform. Returns false when nothing moved. Afterwards the
    /// grab can only be used again through `again`.
    pub fn finish(&mut self, app: &mut App) -> bool {
        app.lock = None;
        if self.xf.abs_diff_eq(DAffine3::IDENTITY, 1e-6) {
            self.abandon(app);
            return false;
        }
        if self.copy {
            app.doc.model.append(&self.held_model(), &self.xf);
            app.sel = app.doc.copy_insts(&self.insts, &self.xf).into_iter().map(Item::Inst).collect();
        } else if self.base.model.edges().count() != app.doc.model.edges().count() {
            // Welding renumbered things.
            app.sel.clear();
        }
        app.commit(std::mem::take(&mut self.base));
        app.offer_retype();
        true
    }
    pub fn abandon(&mut self, app: &mut App) {
        app.restore(std::mem::take(&mut self.base));
    }
    /// For `Tool::retyped`: holds the same things in the restored document and
    /// finishes with another transform.
    pub fn again(&mut self, app: &mut App, xf: DAffine3) -> bool {
        self.base = app.doc.clone();
        self.xf = DAffine3::IDENTITY;
        self.set(app, xf);
        self.finish(app)
    }
    pub fn draw_ghost(&self, app: &App, p: &Painter) {
        if self.copy {
            app.draw_ghost(p, &self.ghost, &self.xf);
        }
    }
}

/// Hard edges of an instance's whole content, in the coordinates it is placed in.
pub fn inst_edges(doc: &Doc, i: &Inst) -> Vec<(DVec3, DVec3)> {
    let mut v = vec![];
    doc.visit(i.def, i.xf, &mut |m, xf| v.extend(model_edges(m, &xf)));
    v
}
fn model_edges(m: &Model, xf: &DAffine3) -> Vec<(DVec3, DVec3)> {
    let at = |v| xf.transform_point3(m.v(v));
    m.edges().filter(|(_, e)| !e.soft).map(|(_, e)| (at(e.a), at(e.b))).collect()
}

impl App {
    pub fn draw_ghost(&self, p: &Painter, edges: &[(DVec3, DVec3)], xf: &DAffine3) {
        for (a, b) in edges {
            let s = Stroke::new(1.2, Color32::from_rgb(40, 110, 230));
            self.seg(p, xf.transform_point3(*a), xf.transform_point3(*b), s);
        }
    }
}
