//! Geometry and instances held by a tool that moves, turns or scales them.

use super::App;
use super::selection::Parts;
use super::snap::Kind;
use super::tools::Pointer;
use crate::doc::{Doc, Inst};
use crate::fold;
use crate::frame::{Frame, usable};
use crate::geom::EPS;
use crate::model::{Face, Model};
use crate::render::Item;
use eframe::egui::{Color32, Painter, Stroke};
use glam::{DAffine3, DVec3};
use std::collections::{HashMap, HashSet};

/// The document always shows the held things under the current transform; `finish`
/// keeps that and `abandon` puts everything back.
pub struct Grab {
    base: Doc,
    items: HashSet<Item>,
    pub verts: HashSet<u32>,
    pub insts: HashSet<u32>,
    pub notes: HashSet<u32>,
    sections: HashSet<u32>,
    xf: DAffine3,
    /// Leaves the originals behind.
    copy: bool,
    /// Edges of what is being copied, where it started.
    ghost: Vec<(DVec3, DVec3)>,
}

impl Grab {
    /// Takes the selection, or the corner, edge, face or instance under the pointer.
    pub fn under(app: &App, e: &Pointer) -> Option<Self> {
        if !app.sel.is_empty() {
            return Self::of(app, app.sel.clone());
        }
        let corner = app.doc.model.verts().find(|(_, p)| e.snap.kind == Kind::End && p.distance(e.snap.p) < 1e-6);
        if let Some((v, _)) = corner {
            return Some(Self { verts: HashSet::from([v]), ..Self::hold(app, HashSet::new()) });
        }
        Self::of(app, app.unit_at(e.pos))
    }
    pub fn of(app: &App, items: HashSet<Item>) -> Option<Self> {
        let g = Self::hold(app, items);
        let held = !g.verts.is_empty() || !g.insts.is_empty() || !g.notes.is_empty() || !g.sections.is_empty();
        held.then_some(g)
    }
    fn hold(app: &App, items: HashSet<Item>) -> Self {
        Self {
            base: app.doc.clone(),
            verts: app.item_verts(&items),
            insts: app.unlocked(&Parts::of(&items).insts),
            notes: app.movable_notes(&items),
            sections: Parts::of(&items).sections,
            items,
            xf: DAffine3::IDENTITY,
            copy: false,
            ghost: vec![],
        }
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
            self.apply(app, false);
        }
    }
    fn apply(&self, app: &mut App, last: bool) {
        app.doc = self.base.clone();
        // Geometry follows only where the instances can, so they never part.
        if !self.copy && app.doc.transform_insts(&self.insts, &self.xf) {
            app.doc.transform_sections(&self.sections, &self.xf);
            let m = &mut app.doc.model;
            if last { m.transform(&self.verts, &self.xf) } else { _ = m.drag(&self.verts, &self.xf) }
            if !self.notes.is_empty() {
                if last {
                    app.doc.relink();
                }
                app.doc.transform_notes(&self.base, &self.notes, &self.xf);
            }
        }
        app.touch_model();
        // An active plane cuts the groups here as well.
        app.stale_rest |= !self.insts.is_empty() || !self.sections.is_empty();
    }
    /// Whether the transform leaves everything held with an extent. Corners that are
    /// not held may still be met: that is welding, and intended.
    pub fn survives(&self, xf: &DAffine3) -> bool {
        let m = &self.base.model;
        let mut held = m.edges().filter(|(_, e)| self.verts.contains(&e.a) && self.verts.contains(&e.b));
        let insts = self.insts.iter().filter_map(|&i| self.base.insts.get(i as usize));
        held.all(|(_, e)| xf.transform_vector3(m.v(e.b) - m.v(e.a)).length() > 2.0 * EPS)
            && insts.into_iter().all(|x| usable(&(*xf * x.xf)))
    }
    /// Normals, in active coordinates, of the faces that would bend if this left them.
    pub fn limits(&self) -> Vec<DVec3> {
        // A section plane is moved across itself.
        if self.verts.is_empty() && self.insts.is_empty() && self.notes.is_empty() && let Some(i) = self.sections.iter().next() {
            let f = Frame::new(self.base.xf());
            let b = self.base.sections.list.get(*i as usize).map(|s| s.placed(&self.base.xf()).basis());
            return b.into_iter().flat_map(|b| [b.u, b.v]).map(|v| f.local_normal(v)).collect();
        }
        fold::limits(&self.base.model, &self.verts)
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
        self.apply(app, false);
    }
    fn held_model(&self) -> Model {
        let p = Parts::of(&self.items);
        self.base.model.extract(&p.faces, &p.edges)
    }
    /// Accepts the current transform. Returns false when nothing moved. Afterwards the
    /// grab can only be used again through `again`.
    pub fn finish(&mut self, app: &mut App) -> bool {
        if self.xf.abs_diff_eq(DAffine3::IDENTITY, 1e-6) {
            self.abandon(app);
            return false;
        }
        self.place(app, &[self.xf])
    }
    /// Like `finish`, but when copying puts one copy at each of the given places. Places
    /// that are taken already, as at the end of a full turn, are skipped.
    pub fn place(&mut self, app: &mut App, at: &[DAffine3]) -> bool {
        app.lock = None;
        if self.copy {
            let mut taken = vec![DAffine3::IDENTITY];
            let (held, notes) = (self.held_model(), self.base.loose_notes(&self.notes));
            app.doc = self.base.clone();
            for xf in at {
                let free = taken.iter().all(|t| !t.abs_diff_eq(*xf, 1e-8));
                if free && self.survives(xf) {
                    taken.push(*xf);
                    app.doc.model.append(&held, xf);
                    app.sel = app.doc.copy_insts(&self.insts, xf).into_iter().map(Item::Inst).collect();
                    app.sel.extend(app.doc.put_notes(&notes, xf).into_iter().map(Item::Note));
                    app.sel.extend(app.doc.copy_sections(&self.sections, xf).into_iter().map(Item::Section));
                }
            }
            if let Some(xf) = taken[1..].last() {
                app.sel.extend(coinciding(&app.doc.model, &held, xf));
            }
        } else {
            self.apply(app, true);
            let size = |m: &Model| (m.edges().count(), m.faces().count());
            if size(&self.base.model) != size(&app.doc.model) {
                // Welding and joining renumbered things.
                app.sel.clear();
            }
        }
        app.commit(std::mem::take(&mut self.base));
        app.offer_retype();
        true
    }
    pub fn abandon(&mut self, app: &mut App) {
        app.lock = None;
        app.restore(std::mem::take(&mut self.base));
    }
    /// For `Tool::retyped`: holds the same things in the restored document and finishes
    /// with another transform, or with copies at other places.
    pub fn again(&mut self, app: &mut App, at: &[DAffine3]) -> bool {
        self.base = app.doc.clone();
        self.xf = DAffine3::IDENTITY;
        self.set(app, at[0]);
        self.place(app, at)
    }
    /// Holds the same things once more after a copy has been placed.
    pub fn hold_again(&mut self, app: &App) {
        self.base = app.doc.clone();
        self.xf = DAffine3::IDENTITY;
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
pub fn model_edges(m: &Model, xf: &DAffine3) -> Vec<(DVec3, DVec3)> {
    let at = |v| xf.transform_point3(m.v(v));
    m.edges().filter(|(_, e)| e.visible()).map(|(_, e)| (at(e.a), at(e.b))).collect()
}

/// The faces and edges of `m` that lie where those of `part` end up.
pub fn coinciding(m: &Model, part: &Model, xf: &DAffine3) -> HashSet<Item> {
    let mut at: Vec<(DVec3, u32)> = m.verts().map(|(i, p)| (p, i)).collect();
    at.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    let find = |v: u32| {
        let p = xf.transform_point3(part.v(v));
        let from = at.partition_point(|q| q.0.x < p.x - EPS);
        at[from..].iter().take_while(|q| q.0.x <= p.x + EPS).find(|q| q.0.distance(p) < EPS).map(|q| q.1)
    };
    let edges: HashMap<[u32; 2], u32> = m.edges().map(|(i, e)| ([e.a.min(e.b), e.a.max(e.b)], i)).collect();
    let corners = |f: &Face, find: &dyn Fn(u32) -> Option<u32>| {
        let mut v = f.loops.iter().flatten().map(|&v| find(v)).collect::<Option<Vec<u32>>>()?;
        v.sort_unstable();
        Some(v)
    };
    let faces: HashMap<Vec<u32>, u32> = m.faces().filter_map(|(i, f)| Some((corners(f, &Some)?, i))).collect();
    let new_edges = part.edges().filter_map(|(_, e)| {
        let (a, b) = (find(e.a)?, find(e.b)?);
        edges.get(&[a.min(b), a.max(b)]).copied().map(Item::Edge)
    });
    let new_faces = part.faces().filter_map(|(_, f)| faces.get(&corners(f, &find)?).copied().map(Item::Face));
    new_edges.chain(new_faces).collect()
}

impl App {
    pub fn draw_ghost(&self, p: &Painter, edges: &[(DVec3, DVec3)], xf: &DAffine3) {
        for (a, b) in edges {
            let s = Stroke::new(1.2, Color32::from_rgb(40, 110, 230));
            self.seg(p, xf.transform_point3(*a), xf.transform_point3(*b), s);
        }
    }
}
