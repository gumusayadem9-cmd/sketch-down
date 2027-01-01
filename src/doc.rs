//! The document: definitions (groups and components), their instances, and
//! which one is being edited.
//!
//! Definition 0 is the scene itself. The definition being edited is checked out
//! into `model` / `insts`, so tools only ever see one plain `Model`, expressed
//! in that definition's own coordinates.

mod clip;
mod inspect;
mod intersect;
mod paint;
mod notes;
mod organise;
mod sections;
mod solids;
mod tree;
mod whole;

pub use clip::Clip;
pub use inspect::{Fault, FaultKind, Findings};
pub use intersect::With;
pub use notes::Round;
pub use organise::{Hidden, Parts};
pub use solids::{Refusal, SolidOp};
pub use tree::{NewDef, Node, Tree};
pub use whole::{Part, Whole};

use crate::frame::usable;
use crate::geom::{EPS, Plane};
use crate::look::{Named, lenient};
use crate::material::{Material, Materials, Paint};
use crate::model::Model;
use crate::note::Note;
use crate::page::Page;
use crate::section::Sections;
use crate::tags::Tags;
use crate::units::Units;
use glam::{DAffine3, DVec3};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Recognises a definition again after copying and pasting. Lasts for the session only.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Id(u64);

impl Default for Id {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "InstFile")]
pub struct Inst {
    pub def: usize,
    /// The definition's coordinates → those of the definition holding this instance.
    pub xf: DAffine3,
    /// Shows on the faces inside that have no colour of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Paint>,
    /// Like `Edge::hidden`.
    #[serde(skip_serializing_if = "is_zero")]
    pub hidden: u32,
    /// See `tags`; 0 for none.
    #[serde(skip_serializing_if = "is_zero")]
    pub tag: u32,
    /// Cannot be moved, changed or erased until it is unlocked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Tells it from the others beside it, when something refers to it; else 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub key: u32,
}

impl Inst {
    pub fn new(def: usize, xf: DAffine3) -> Self {
        Self { def, xf, color: None, hidden: 0, tag: 0, locked: false, key: 0 }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What an instance passes on to everything inside it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Look {
    pub color: Option<Paint>,
    pub hidden: bool,
    /// The tag of what it is in, for what has none of its own.
    pub tag: u32,
    /// One of the tags around it is switched off.
    pub off: bool,
    /// Section planes in the world that cut it.
    pub cuts: Vec<Plane>,
}

impl Look {
    /// The look inside an instance that itself has this look around it.
    fn within(&self, i: &Inst, tags: &Tags) -> Self {
        Self {
            color: i.color.or(self.color),
            hidden: self.hidden || i.hidden > 0,
            tag: if i.tag > 0 { i.tag } else { self.tag },
            off: self.off || !tags.shows(i.tag),
            cuts: self.cuts.clone(),
        }
    }
}

/// Version 2 files only knew translations (`at`).
#[derive(Deserialize)]
struct InstFile {
    def: usize,
    xf: Option<DAffine3>,
    at: Option<DVec3>,
    color: Option<Paint>,
    #[serde(default)]
    hidden: u32,
    #[serde(default)]
    tag: u32,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    key: u32,
}

impl TryFrom<InstFile> for Inst {
    type Error = &'static str;
    fn try_from(f: InstFile) -> Result<Self, Self::Error> {
        let xf = f.xf.or(f.at.map(DAffine3::from_translation)).ok_or("instance without a position")?;
        let InstFile { def, color, hidden, tag, locked, key, .. } = f;
        if usable(&xf) { Ok(Self { def, xf, color, hidden, tag, locked, key }) } else { Err("invalid instance transform") }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Def {
    pub name: String,
    /// Copies of a component change together; copies of a group are independent.
    #[serde(default)]
    pub component: bool,
    pub model: Model,
    #[serde(default)]
    pub insts: Vec<Inst>,
    /// Guides, dimensions and texts.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::note::lenient")]
    notes: Vec<Note>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Sections::is_empty")]
    pub sections: Sections,
    #[serde(skip)]
    id: Id,
}

/// Definitions are shared, so cloning a document for undo copies only the active model.
#[derive(Clone)]
pub struct Doc {
    defs: Vec<Arc<Def>>,
    /// Instance indices leading from the scene to the active definition.
    path: Vec<usize>,
    /// Places the scene's own axes in the world.
    root: DAffine3,
    pub model: Model,
    pub insts: Vec<Inst>,
    pub materials: Arc<Materials>,
    pub notes: Vec<Note>,
    pub tags: Arc<Tags>,
    pub sections: Sections,
    /// Saved views, shown as tabs.
    pub pages: Arc<Vec<Page>>,
    /// Kept by name.
    pub styles: Arc<Vec<Named>>,
    /// How lengths are shown; not kept up to date in between either.
    pub units: Option<Units>,
    /// The view when the file was saved; not kept up to date in between.
    pub last_view: Option<Arc<Page>>,
}

/// Where a piece of geometry sits relative to the active definition.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// Inside instance `i` of the active definition.
    Inst(usize),
    /// Elsewhere in the scene.
    Outside,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    defs: Vec<Def>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    materials: Vec<Material>,
    /// Absent from older files, and ignored by older programs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pages: Vec<Page>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient")]
    styles: Vec<Named>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    axes: Option<DAffine3>,
    #[serde(default, skip_serializing_if = "Tags::is_empty")]
    tags: Tags,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::look::lenient")]
    units: Option<Units>,
}

impl Default for Doc {
    fn default() -> Self {
        Self::from_model(Model::default())
    }
}

impl Doc {
    pub fn from_model(model: Model) -> Self {
        Self {
            defs: vec![Arc::default()],
            path: vec![],
            root: DAffine3::IDENTITY,
            model,
            insts: vec![],
            notes: vec![],
            materials: Arc::default(),
            sections: Sections::default(),
            tags: Arc::default(),
            units: None,
            pages: Arc::default(),
            styles: Arc::default(),
            last_view: None,
        }
    }

    // ---- structure --------------------------------------------------------

    pub fn active(&self) -> usize {
        self.path.iter().fold(0, |d, &i| self.defs[d].insts[i].def)
    }
    /// Places the active definition in the world.
    pub fn xf(&self) -> DAffine3 {
        let mut d = 0;
        let mut xf = self.root;
        for &i in &self.path {
            let inst = self.defs[d].insts[i];
            xf *= inst.xf;
            d = inst.def;
        }
        xf
    }
    pub fn depth(&self) -> usize {
        self.path.len()
    }
    /// Names from the scene's first group down to the active one.
    pub fn trail(&self) -> Vec<&str> {
        let mut d = 0;
        let step = |&i: &usize| {
            d = self.defs[d].insts[i].def;
            &self.defs[d].name[..]
        };
        self.path.iter().map(step).collect()
    }
    pub fn name(&self, def: usize) -> &str {
        &self.defs[def].name
    }
    pub fn rename(&mut self, def: usize, name: String) {
        Arc::make_mut(&mut self.defs[def]).name = name;
    }
    pub fn is_component(&self, def: usize) -> bool {
        self.defs[def].component
    }
    /// Geometry of a definition, taking the checked-out copy when it is active.
    pub fn parts(&self, def: usize) -> (&Model, &[Inst]) {
        if def == self.active() {
            (&self.model, &self.insts)
        } else {
            (&self.defs[def].model, &self.defs[def].insts)
        }
    }
    fn check_in(&mut self) {
        let a = self.active();
        let d = Arc::make_mut(&mut self.defs[a]);
        d.model = self.model.clone();
        d.insts = self.insts.clone();
        (d.notes, d.sections) = (self.notes.clone(), self.sections.clone());
    }
    fn check_out(&mut self) {
        let d = &self.defs[self.active()];
        (self.model, self.insts) = (d.model.clone(), d.insts.clone());
        (self.notes, self.sections) = (d.notes.clone(), d.sections.clone());
    }
    /// How often each definition is referenced by something still in use.
    fn refs(&self) -> Vec<usize> {
        let mut n = vec![0; self.defs.len()];
        let mut seen = vec![false; self.defs.len()];
        let mut todo = vec![0];
        seen[0] = true;
        while let Some(d) = todo.pop() {
            for i in self.parts(d).1 {
                n[i.def] += 1;
                if !std::mem::replace(&mut seen[i.def], true) {
                    todo.push(i.def);
                }
            }
        }
        n
    }
    pub fn count(&self, def: usize) -> usize {
        self.refs()[def]
    }
    /// Whether what is being edited appears in more than one place.
    pub fn edits_elsewhere(&self) -> bool {
        let refs = if self.path.is_empty() { return false } else { self.refs() };
        let mut d = 0;
        self.path.iter().any(|&i| {
            d = self.defs[d].insts[i].def;
            refs[d] > 1
        })
    }
    /// Components in use, as (definition, number of references).
    pub fn components(&self) -> Vec<(usize, usize)> {
        let r = self.refs();
        (1..self.defs.len()).filter(|&d| self.defs[d].component && r[d] > 0).map(|d| (d, r[d])).collect()
    }
    /// Whether an instance of `def` may be put into the active definition without a cycle.
    pub fn can_place(&self, def: usize) -> bool {
        let a = self.active();
        let mut todo = vec![def];
        while let Some(d) = todo.pop() {
            if d == a {
                return false;
            }
            todo.extend(self.parts(d).1.iter().map(|i| i.def));
        }
        true
    }

    // ---- traversal ----------------------------------------------------------

    /// Visits a definition's whole content, nested instances included.
    pub fn visit<'a>(&'a self, def: usize, xf: DAffine3, f: &mut dyn FnMut(&'a Model, DAffine3)) {
        let (m, insts) = self.parts(def);
        f(m, xf);
        for i in insts {
            self.visit(i.def, xf * i.xf, f);
        }
    }
    fn visit_looks<'a>(&'a self, def: usize, xf: DAffine3, look: Look, f: &mut dyn FnMut(&'a Model, DAffine3, Look)) {
        let (m, insts) = self.parts(def);
        let look = look.cut(self.sections_of(def), &xf);
        f(m, xf, look.clone());
        for i in insts {
            self.visit_looks(i.def, xf * i.xf, look.within(i, &self.tags), f);
        }
    }
    /// Look of the active definition where it is being edited.
    pub fn look(&self) -> Look {
        let (mut d, mut xf, mut look) = (0, self.root, Look::default());
        for &i in &self.path {
            let inst = &self.defs[d].insts[i];
            look = look.cut(&self.defs[d].sections, &xf).within(inst, &self.tags);
            (d, xf) = (inst.def, xf * inst.xf);
        }
        look.cut(&self.sections, &xf)
    }
    /// Visits everything except the active model itself, in world coordinates.
    pub fn visit_rest<'a>(&'a self, f: &mut dyn FnMut(&'a Model, DAffine3, Place, Look)) {
        let (mut d, mut xf, mut look) = (0, self.root, Look::default());
        for &step in &self.path {
            let def = &self.defs[d];
            look = look.cut(&def.sections, &xf);
            f(&def.model, xf, Place::Outside, look.clone());
            for (_, x) in def.insts.iter().enumerate().filter(|(i, _)| *i != step) {
                self.visit_looks(x.def, xf * x.xf, look.within(x, &self.tags), &mut |m, p, l| f(m, p, Place::Outside, l));
            }
            look = look.within(&def.insts[step], &self.tags);
            xf *= def.insts[step].xf;
            d = def.insts[step].def;
        }
        look = look.cut(&self.sections, &xf);
        for (i, x) in self.insts.iter().enumerate() {
            self.visit_looks(x.def, xf * x.xf, look.within(x, &self.tags), &mut |m, p, l| f(m, p, Place::Inst(i), l));
        }
    }
    /// Like `flat`, with colours of instances given to the faces that show them.
    #[cfg(test)]
    pub fn painted(&self) -> Vec<(Cow<'_, Model>, DAffine3)> {
        let mut v = vec![];
        self.visit_looks(0, self.root, Look::default(), &mut |m, xf, look| {
            v.push((look.color.map_or(Cow::Borrowed(m), |c| Cow::Owned(m.with_base_colour(c))), xf));
        });
        v
    }
    /// The complete scene in world coordinates.
    pub fn flat(&self) -> Vec<(&Model, DAffine3)> {
        let mut v = vec![];
        self.visit(0, self.root, &mut |m, xf| v.push((m, xf)));
        v
    }
    fn def_bounds(&self, def: usize, xf: DAffine3) -> Option<(DVec3, DVec3)> {
        let mut b: Option<(DVec3, DVec3)> = None;
        self.visit(def, xf, &mut |m, xf| {
            for (_, p) in m.verts() {
                let p = xf.transform_point3(p);
                b = Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
            }
        });
        b
    }
    /// Extent of an instance along the active axes.
    pub fn inst_bounds(&self, i: usize) -> Option<(DVec3, DVec3)> {
        let x = self.insts.get(i)?;
        self.def_bounds(x.def, x.xf)
    }
    /// Extent of an instance along its own axes, before it is placed.
    pub fn own_bounds(&self, i: usize) -> Option<(DVec3, DVec3)> {
        self.def_bounds(self.insts.get(i)?.def, DAffine3::IDENTITY)
    }
    /// Edges of an instance's bounding box, which turns and stretches with it.
    pub fn inst_box(&self, i: usize) -> Vec<(DVec3, DVec3)> {
        let Some(x) = self.insts.get(i) else { return vec![] };
        let edges = self.def_bounds(x.def, DAffine3::IDENTITY).into_iter().flat_map(box_edges);
        edges.map(|(a, b)| (x.xf.transform_point3(a), x.xf.transform_point3(b))).collect()
    }
    /// Volume of an instance whose parts are all closed, in active units.
    pub fn inst_volume(&self, i: usize) -> Option<f64> {
        let x = self.insts.get(i)?;
        let mut v = Some(0.0);
        self.visit(x.def, x.xf, &mut |m, xf| {
            if !m.is_empty() {
                v = v.zip(m.volume()).map(|(a, b)| a + b * xf.matrix3.determinant().abs());
            }
        });
        v.filter(|v| *v > 0.0)
    }

    // ---- editing ---------------------------------------------------------------

    /// Starts editing instance `i`. A copied group becomes independent first.
    pub fn enter(&mut self, i: usize) {
        let Some(def) = self.insts.get(i).map(|x| x.def) else { return };
        if !self.defs[def].component {
            self.make_unique(i);
        }
        self.check_in();
        self.path.push(i);
        self.check_out();
    }
    /// Returns to the enclosing definition; an emptied group vanishes.
    pub fn exit(&mut self) -> bool {
        if self.path.is_empty() {
            return false;
        }
        let def = self.active();
        self.check_in();
        self.path.pop();
        self.check_out();
        let d = &self.defs[def];
        if d.model.is_empty() && d.insts.is_empty() && d.notes.is_empty() {
            self.insts.retain(|x| x.def != def);
        }
        true
    }
    /// Gives an instance its own copy of a shared definition.
    pub fn make_unique(&mut self, i: usize) {
        let def = self.insts[i].def;
        if self.count(def) > 1 {
            let name = self.next_name(&self.defs[def].name);
            let sections = self.renumbered(&self.defs[def].sections);
            let copy = Def { name, sections, id: Id::default(), ..(*self.defs[def]).clone() };
            self.defs.push(Arc::new(copy));
            self.insts[i].def = self.defs.len() - 1;
        }
    }
    /// "Grup 1" → the lowest free "Grup n".
    fn next_name(&self, like: &str) -> String {
        let stem = like.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        let refs = self.refs();
        let taken = |n: &str| self.defs.iter().zip(&refs).any(|(d, r)| *r > 0 && d.name == n);
        (1..).map(|k| format!("{stem} {k}")).find(|n| !taken(n)).unwrap()
    }
    /// Moves geometry and instances into a new definition; returns its instance.
    /// The group's axes are parallel to the active ones, its origin is the lowest corner.
    pub fn make_group(
        &mut self,
        faces: &HashSet<u32>,
        edges: &HashSet<u32>,
        insts: &HashSet<u32>,
        component: bool,
        stem: &str,
    ) -> Option<usize> {
        // Turning one existing group into a component needs no extra nesting.
        if let (true, true, 1) = (faces.is_empty(), edges.is_empty(), insts.len()) {
            let i = *insts.iter().next().unwrap() as usize;
            let def = self.insts[i].def;
            if component && !self.defs[def].component {
                self.make_unique(i);
                let name = self.next_name(stem);
                let d = Arc::make_mut(&mut self.defs[self.insts[i].def]);
                (d.component, d.name) = (true, name);
                return Some(i);
            }
        }
        let boxes = insts.iter().filter_map(|&i| self.inst_bounds(i as usize).map(|b| b.0));
        let low = boxes.reduce(DVec3::min);
        let mut model = self.model.detach(faces, edges);
        let at = [model.bounds().map(|b| b.0), low].into_iter().flatten().reduce(DVec3::min)?;
        self.pinned(&mut model);
        let all: HashSet<u32> = model.verts().map(|v| v.0).collect();
        model.translate(&all, -at);
        let (inner, outer): (Vec<_>, Vec<_>) =
            self.insts.iter().enumerate().partition(|(i, _)| insts.contains(&(*i as u32)));
        let back = DAffine3::from_translation(-at);
        let inner = inner.into_iter().map(|(_, x)| Inst { xf: back * x.xf, ..*x }).collect();
        let outer = outer.into_iter().map(|(_, x)| *x).collect();
        let name = self.next_name(stem);
        self.insts = outer;
        self.defs.push(Arc::new(Def { name, component, model, insts: inner, ..Def::default() }));
        self.insts.push(Inst::new(self.defs.len() - 1, DAffine3::from_translation(at)));
        Some(self.insts.len() - 1)
    }
    /// Dissolves instances into the active definition.
    pub fn explode(&mut self, which: &HashSet<u32>) {
        let old = std::mem::take(&mut self.insts);
        let (mut add, mut notes) = (vec![], vec![]);
        for (i, x) in old.into_iter().enumerate() {
            if which.contains(&(i as u32)) && !x.locked {
                let d = self.defs[x.def].clone();
                self.adopt_sections(&d, &x);
                let mut m = x.color.map_or_else(|| d.model.clone(), |c| d.model.with_base_colour(c));
                self.pinned(&mut m);
                // What had no tag was seen by that of the group.
                let tag = |t: u32| if t > 0 { t } else { x.tag };
                if x.tag > 0 {
                    m.tag_untagged(x.tag);
                }
                self.model.append(&m, &x.xf);
                let inner = |y: &Inst| Inst { xf: x.xf * y.xf, color: y.color.or(x.color), tag: tag(y.tag), ..*y };
                add.extend(d.insts.iter().map(inner));
                let loose = d.notes.iter().map(|n| self.note_placed(x.def, n).loose());
                notes.extend(loose.map(|n| (Note { tag: tag(n.tag), ..n }, x.xf)));
            } else {
                self.insts.push(x);
            }
        }
        for mut x in add {
            if self.insts.iter().any(|y| y.key == x.key) {
                x.key = 0;
            }
            self.insts.push(x);
        }
        for (n, xf) in notes {
            self.put_notes(&[n], &xf);
        }
    }
    pub fn remove_insts(&mut self, which: &HashSet<u32>) {
        let mut i = 0;
        self.insts.retain(|x| {
            i += 1;
            x.locked || !which.contains(&(i - 1))
        });
    }
    /// Applies a transform given in active coordinates. Refuses, changing nothing,
    /// when an instance would end up flat.
    pub fn transform_insts(&mut self, which: &HashSet<u32>, by: &DAffine3) -> bool {
        let mut new = self.insts.clone();
        for &i in which {
            if let Some(x) = new.get_mut(i as usize).filter(|x| !x.locked) {
                x.xf = *by * x.xf;
            }
        }
        let ok = new.iter().all(|x| usable(&x.xf));
        if ok {
            self.insts = new;
        }
        ok
    }
    /// Copies instances, transformed; returns the new indices.
    pub fn copy_insts(&mut self, which: &HashSet<u32>, by: &DAffine3) -> Vec<u32> {
        let new: Vec<Inst> = self
            .insts
            .iter()
            .enumerate()
            .filter(|(i, _)| which.contains(&(*i as u32)))
            .map(|(_, x)| Inst { xf: *by * x.xf, key: 0, ..*x })
            .filter(|x| usable(&x.xf))
            .collect();
        let first = self.insts.len() as u32;
        self.insts.extend(new);
        (first..self.insts.len() as u32).collect()
    }
    pub fn last_hidden(&self) -> u32 {
        let own = self.insts.iter().map(|i| i.hidden).chain(self.notes.iter().map(|n| n.hidden));
        let all = own.chain(self.sections.list.iter().map(|s| s.hidden));
        all.max().unwrap_or(0).max(self.model.last_hidden())
    }
    /// Shows everything in the active definition hidden at `stamp` or later.
    pub fn unhide_since(&mut self, stamp: u32) {
        self.model.unhide_since(stamp);
        self.insts.iter_mut().filter(|i| i.hidden >= stamp).for_each(|i| i.hidden = 0);
        self.notes.iter_mut().filter(|n| n.hidden >= stamp).for_each(|n| n.hidden = 0);
        self.sections.list.iter_mut().filter(|s| s.hidden >= stamp).for_each(|s| s.hidden = 0);
    }
    pub fn hide_insts(&mut self, which: &HashSet<u32>, stamp: u32) {
        for &i in which {
            self.insts.get_mut(i as usize).into_iter().for_each(|i| i.hidden = stamp);
        }
    }
    pub fn paint_insts(&mut self, which: &HashSet<u32>, color: Option<Paint>) {
        for &i in which {
            self.insts.get_mut(i as usize).into_iter().filter(|i| !i.locked).for_each(|i| i.color = color);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.model.is_empty() && self.insts.is_empty() && self.notes.is_empty()
    }
    /// Rough size of what it does not share with the version that came after it.
    pub fn bytes_beside(&self, next: &Self) -> usize {
        let small = (self.insts.len() + self.sections.list.len()) * 128 + self.notes.len() * 320;
        self.model.bytes_beside(&next.model) + small + self.defs.len() * 8 + 256
    }

    // ---- persistence --------------------------------------------------------------

    pub fn to_json(&self) -> serde_json::Result<String> {
        let mut d = self.clone();
        d.check_in();
        let refs = d.refs();
        // Leave deleted definitions out.
        let mut map = vec![usize::MAX; d.defs.len()];
        let live: Vec<usize> = (0..d.defs.len()).filter(|&i| i == 0 || refs[i] > 0).collect();
        for (new, &old) in live.iter().enumerate() {
            map[old] = new;
        }
        let defs = live
            .iter()
            .map(|&i| {
                let mut x = (*d.defs[i]).clone();
                x.insts.iter_mut().for_each(|y| y.def = map[y.def]);
                x
            })
            .collect();
        let materials = d.materials.iter().map(|m| (**m).clone()).collect();
        let mut pages = d.pages.to_vec();
        for h in pages.iter_mut().filter_map(|p| p.hidden.as_mut()) {
            h.retain_mut(|h| {
                h.def = map.get(h.def).copied().unwrap_or(usize::MAX);
                h.def != usize::MAX
            });
        }
        let (pages, view) = (pages, d.last_view.as_deref().cloned());
        let axes = Some(d.root).filter(|r| *r != DAffine3::IDENTITY);
        serde_json::to_string(&File { version: 3, defs, materials, pages, styles: d.styles.to_vec(), view, axes, tags: (*d.tags).clone(), units: d.units })
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Probe {
            version: Option<u32>,
        }
        let probe: Probe = serde_json::from_str(s).map_err(|e| e.to_string())?;
        match probe.version {
            // The first release stored a bare model.
            None => return Model::from_json(s).map(Self::from_model),
            Some(2 | 3) => {}
            Some(v) => return Err(format!("unsupported file version {v}")),
        }
        let file: File = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let n = file.defs.len();
        if n == 0 {
            return Err("empty document".into());
        }
        let mut defs = vec![];
        for mut d in file.defs {
            if d.insts.iter().any(|i| i.def == 0 || i.def >= n) {
                return Err("invalid instance".into());
            }
            d.model = d.model.validated()?;
            d.sections = d.sections.checked();
            defs.push(Arc::new(d));
        }
        // Repeatedly drop definitions whose children are all known: leftovers are cyclic.
        let mut done = vec![false; n];
        let mut copies = vec![1.0f64; n];
        for depth in 0.. {
            let ready: Vec<usize> =
                (0..n).filter(|&i| !done[i] && defs[i].insts.iter().all(|x| done[x.def])).collect();
            if ready.is_empty() {
                break;
            }
            // Visiting goes as deep as this and sees every copy.
            ready.iter().for_each(|&i| copies[i] += defs[i].insts.iter().map(|x| copies[x.def]).sum::<f64>());
            if depth >= MOST_DEPTH || ready.iter().any(|&i| copies[i] > MOST_COPIES) {
                return Err("too many groups within groups".into());
            }
            ready.into_iter().for_each(|i| done[i] = true);
        }
        if done.contains(&false) {
            return Err("definition contains itself".into());
        }
        let mut doc = Self {
            defs,
            materials: Arc::new(Materials::from_file(file.materials)?),
            pages: Arc::new(file.pages.into_iter().map(Page::checked).collect()),
            styles: Arc::new(file.styles),
            last_view: file.view.map(|v| Arc::new(v.checked())),
            tags: Arc::new(file.tags.checked()),
            units: file.units.map(Units::checked),
            root: file.axes.filter(rigid).unwrap_or(DAffine3::IDENTITY),
            ..Self::default()
        };
        doc.check_out();
        Ok(doc)
    }
}

/// Groups within groups and copies in all that a file may have, far beyond what can be worked with.
const MOST_DEPTH: usize = 500;
const MOST_COPIES: f64 = 1e7;

/// Turns and shifts only.
pub fn rigid(xf: &DAffine3) -> bool {
    let m = &xf.matrix3;
    xf.is_finite() && (m.transpose() * *m).abs_diff_eq(glam::DMat3::IDENTITY, 1e-9) && m.determinant() > 0.0
}

/// Twelve edges of a box, slightly inflated to stand clear of the content.
fn box_edges((lo, hi): (DVec3, DVec3)) -> Vec<(DVec3, DVec3)> {
    let gap = EPS + lo.distance(hi) * 0.003;
    let (lo, hi) = (lo - gap, hi + gap);
    let c = |i: usize| {
        DVec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    };
    (0..8).flat_map(|i| [1, 2, 4].into_iter().filter(move |b| i & b == 0).map(move |b| (c(i), c(i | b)))).collect()
}

#[cfg(test)]
mod limit_tests;

#[cfg(test)]
pub mod tests {
    use super::*;
    use glam::{DQuat, dvec3};

    pub fn set(i: impl IntoIterator<Item = u32>) -> HashSet<u32> {
        i.into_iter().collect()
    }
    pub fn shift(x: f64) -> DAffine3 {
        DAffine3::from_translation(dvec3(x, 0., 0.))
    }
    pub fn add_box(d: &mut Doc, x: f64) {
        let p = [dvec3(x, 0., 0.), dvec3(x + 1., 0., 0.), dvec3(x + 1., 1., 0.), dvec3(x, 1., 0.)];
        let old: HashSet<u32> = d.model.faces().map(|f| f.0).collect();
        d.model.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let f = d.model.faces().map(|f| f.0).find(|f| !old.contains(f)).unwrap();
        d.model.push_pull(f, 1.0);
    }
    /// A box at x = 1 turned into a group or component.
    pub fn grouped(component: bool) -> Doc {
        let mut d = Doc::default();
        add_box(&mut d, 1.0);
        let f = d.model.faces().map(|f| f.0).collect();
        d.make_group(&f, &set([]), &set([]), component, "G").unwrap();
        d
    }
    pub fn total(d: &Doc) -> f64 {
        d.flat().iter().filter_map(|(m, xf)| Some(m.volume()? * xf.matrix3.determinant().abs())).sum()
    }
    pub fn raise(d: &mut Doc) {
        let f = d.model.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
        d.model.push_pull(f, 1.0);
    }

    #[test]
    fn grouping_isolates_geometry() {
        let mut d = grouped(false);
        assert!(d.model.is_empty());
        assert_eq!(d.insts[0].xf, shift(1.));
        // A touching box no longer sticks to it.
        add_box(&mut d, 2.0);
        assert_eq!(d.model.volume(), Some(1.0));
        assert_eq!(d.inst_bounds(0).unwrap().1.x.round(), 2.0);
        assert_eq!(total(&d), 2.0);
    }

    #[test]
    fn component_copies_change_together_group_copies_do_not() {
        for (component, volume) in [(true, 4.0), (false, 3.0)] {
            let mut d = grouped(component);
            assert_eq!(d.copy_insts(&set([0]), &shift(5.)), [1]);
            d.enter(1);
            assert_eq!(d.xf(), shift(6.));
            raise(&mut d);
            assert_eq!(total(&d), volume);
            assert!(d.exit());
            assert_eq!(total(&d), volume);
            assert_eq!(d.count(d.insts[0].def), if component { 2 } else { 1 });
        }
    }

    #[test]
    fn make_unique_separates_components() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), &shift(5.));
        d.make_unique(1);
        d.enter(1);
        raise(&mut d);
        d.exit();
        assert_eq!(total(&d), 3.0);
        assert_ne!(d.name(d.insts[0].def), d.name(d.insts[1].def));
    }

    #[test]
    fn nesting_and_explode() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), &shift(3.));
        let i = d.make_group(&set([]), &set([]), &set([0, 1]), false, "Outer").unwrap();
        assert_eq!((d.insts.len(), total(&d)), (1, 2.0));
        d.enter(i);
        assert_eq!(d.insts.len(), 2);
        assert!(!d.can_place(d.active()));
        d.enter(1);
        assert_eq!(d.xf(), shift(4.));
        assert_eq!(d.trail().len(), 2);
        // Nothing may contain itself, directly or through the outer group.
        assert!(!d.can_place(d.active()));
        let mut outside = 0;
        d.visit_rest(&mut |m, xf, p, _| {
            assert_eq!(p, Place::Outside);
            if !m.is_empty() {
                assert_eq!(xf, shift(1.));
                outside += 1;
            }
        });
        assert_eq!(outside, 1);
        d.exit();
        d.exit();
        d.explode(&set([0]));
        assert_eq!(d.insts.len(), 2);
        assert_eq!(d.insts[1].xf, shift(4.));
        d.explode(&set([0, 1]));
        assert_eq!((d.insts.len(), d.model.volume()), (0, Some(2.0)));
    }

    #[test]
    fn group_becomes_component_without_nesting() {
        let mut d = grouped(false);
        d.make_group(&set([]), &set([]), &set([0]), true, "C").unwrap();
        assert_eq!(d.components(), [(d.insts[0].def, 1)]);
        assert_eq!(total(&d), 1.0);
    }

    #[test]
    fn emptied_group_disappears() {
        let mut d = grouped(false);
        d.enter(0);
        let e = d.model.edges().map(|e| e.0).collect();
        d.model.erase_edges(&e);
        d.exit();
        assert!(d.is_empty());
    }

    #[test]
    fn views_are_saved_and_old_files_still_load() {
        let mut d = Doc::default();
        let plain = d.to_json().unwrap();
        assert!(!plain.contains("pages") && !plain.contains("view"), "nothing new without scenes");
        assert!(Doc::from_json(&plain).unwrap().pages.is_empty());

        let mut p = Page { name: "Giriş".into(), ..Page::default() };
        p.camera.set_projection(crate::camera::Projection::Parallel, DVec3::ZERO);
        p.look.shadows.on = true;
        d.pages = Arc::new(vec![p.clone(), Page::default()]);
        d.last_view = Some(Arc::new(p.clone()));
        let r = Doc::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(*r.pages, *d.pages);
        assert_eq!(r.last_view.as_deref(), Some(&p));

        d.styles = Arc::new(vec![Named { name: "Sunum".into(), style: crate::look::PRESETS[2].2 }]);
        assert_eq!(Doc::from_json(&d.to_json().unwrap()).unwrap().styles, d.styles);
        assert!(Doc::from_json(&plain.replacen('{', r#"{"styles":7,"#, 1)).unwrap().styles.is_empty());

        // Damaged or newer views do not keep the model from opening.
        let odd = plain.replacen('{', r#"{"pages":[{"name":"a","camera":{"fov":-3},"look":5},{"camera":"x"}],"#, 1);
        let r = Doc::from_json(&odd).unwrap();
        assert_eq!(r.pages.len(), 2);
        assert_eq!((r.pages[0].name.as_str(), r.pages[0].camera), ("a", Default::default()));
    }

    #[test]
    fn json_round_trip() {
        let mut d = grouped(true);
        d.copy_insts(&set([0]), &shift(5.));
        // Saved while editing inside, with one abandoned definition.
        d.make_unique(1);
        d.remove_insts(&set([1]));
        d.enter(0);
        raise(&mut d);
        let s = d.to_json().unwrap();
        let e = Doc::from_json(&s).unwrap();
        assert_eq!((e.defs.len(), e.depth(), e.insts.len()), (2, 0, 1));
        assert_eq!(total(&e), 2.0);
        // Files from the first version still open.
        let old = serde_json::to_string(&d.model).unwrap();
        assert_eq!(total(&Doc::from_json(&old).unwrap()), 2.0);
        let m = r#"{"verts":[],"edges":[],"faces":[]}"#;
        let cyc = format!(r#"{{"version":2,"defs":[{{"name":"","model":{m}}},{{"name":"","model":{m},"insts":[{{"def":1,"at":[0,0,0]}}]}}]}}"#);
        assert!(Doc::from_json(&cyc).is_err());
        assert!(Doc::from_json(r#"{"version":9}"#).is_err());
    }

    // ---- full transforms ----

    pub fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }
    /// Rotated, unevenly scaled and mirrored.
    pub fn skewed() -> DAffine3 {
        DAffine3::from_scale_rotation_translation(
            dvec3(-1.5, 2.0, 0.5),
            DQuat::from_axis_angle(dvec3(1., -2., 3.).normalize(), 0.8),
            dvec3(3., -4., 5.),
        )
    }
    /// A 1×1×2 component twice inside a group, everything rotated, scaled and mirrored.
    pub fn nested() -> (Doc, f64) {
        let mut d = grouped(true);
        d.enter(0);
        raise(&mut d);
        d.exit();
        let by = DAffine3::from_scale_rotation_translation(dvec3(1., -3., 1.), DQuat::from_rotation_z(0.5), dvec3(6., 1., 2.));
        d.copy_insts(&set([0]), &by);
        d.make_group(&set([]), &set([]), &set([0, 1]), false, "Outer").unwrap();
        assert!(d.transform_insts(&set([0]), &skewed()));
        (d, (2.0 + 2.0 * 3.0) * 1.5)
    }
    /// All vertices in the world, sorted, so that scenes can be compared.
    pub fn world_verts(d: &Doc) -> Vec<[i64; 3]> {
        let mut v: Vec<_> = d
            .flat()
            .iter()
            .flat_map(|(m, xf)| m.verts().map(|(_, p)| xf.transform_point3(p).to_array().map(|c| (c * 1e6).round() as i64)))
            .collect();
        v.sort_unstable();
        v
    }
    /// Signed volume; positive only when every face winds outward.
    fn signed(tris: impl Iterator<Item = [DVec3; 3]>) -> f64 {
        tris.map(|[a, b, c]| a.dot(b.cross(c))).sum::<f64>() / 6.0
    }

    #[test]
    fn volume_and_bounds_follow_nested_transforms() {
        let (d, v) = nested();
        near(total(&d), v);
        near(d.inst_volume(0).unwrap(), v);
        let (lo, hi) = d.inst_bounds(0).unwrap();
        for [x, y, z] in world_verts(&d) {
            let p = dvec3(x as f64, y as f64, z as f64) * 1e-6;
            assert!(p.cmpge(lo - 1e-5).all() && p.cmple(hi + 1e-5).all());
        }
        assert_eq!(d.inst_box(0).len(), 12);
    }

    #[test]
    fn entering_and_leaving_moves_nothing() {
        let (mut d, v) = nested();
        let before = world_verts(&d);
        let outer = d.insts[0].xf;
        d.enter(0);
        assert_eq!(world_verts(&d), before);
        let inner = d.insts[1].xf;
        d.enter(1);
        assert_eq!(world_verts(&d), before);
        assert_eq!(d.xf(), outer * inner);
        // The active model and its surroundings together are the whole scene.
        let mut n = d.model.verts().count();
        d.visit_rest(&mut |m, _, _, _| n += m.verts().count());
        assert_eq!(n, before.len());
        d.exit();
        d.exit();
        assert_eq!(world_verts(&d), before);
        // An edit made in local units arrives scaled in the world, in both copies.
        d.enter(0);
        d.enter(1);
        raise(&mut d);
        near(total(&d), v * 1.5);
    }

    #[test]
    fn explode_bakes_transforms_in() {
        let (mut d, v) = nested();
        let before = world_verts(&d);
        d.explode(&set([0]));
        assert_eq!((d.insts.len(), world_verts(&d)), (2, before.clone()));
        d.explode(&set([0, 1]));
        assert_eq!((d.insts.len(), world_verts(&d)), (0, before));
        near(d.model.volume().unwrap(), v);
        let m = &d.model;
        near(signed(m.faces().flat_map(|(_, f)| m.triangles(f)).map(|t| t.map(|v| m.v(v)))), v);
        for (_, f) in m.faces() {
            assert!(m.area(f) > 0.0, "contour and normal disagree");
        }
    }

    #[test]
    fn export_winds_outward() {
        let (d, v) = nested();
        let stl = crate::export::stl::write(&d.tree());
        let num = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64;
        let tris: Vec<[DVec3; 4]> = stl[84..]
            .as_chunks::<50>()
            .0
            .iter()
            .map(|t| std::array::from_fn(|i| dvec3(num(&t[i * 12..]), num(&t[i * 12 + 4..]), num(&t[i * 12 + 8..]))))
            .collect();
        for [n, a, b, c] in &tris {
            assert!((*b - *a).cross(*c - *a).normalize().distance(*n) < 1e-3);
        }
        let vol = signed(tris.iter().map(|t| [t[1], t[2], t[3]])) * 1e-9;
        assert!((vol - v).abs() < 1e-3, "{vol}");

        let o = String::from_utf8(crate::export::obj::write(&d.tree(), "a").main).unwrap();
        let nums = |l: &str| l.split(' ').skip(1).map(|x| x.parse::<f64>().unwrap()).collect::<Vec<_>>();
        let verts: Vec<DVec3> = o.lines().filter(|l| l.starts_with("v ")).map(|l| DVec3::from_slice(&nums(l))).collect();
        let faces = o.lines().filter(|l| l.starts_with("f ")).map(nums);
        let fan = |f: Vec<f64>| (2..f.len()).map(|i| [0, i - 1, i].map(|i| verts[f[i] as usize - 1])).collect::<Vec<_>>();
        near(signed(faces.flat_map(fan)), v);
    }

    #[test]
    fn grouping_inside_a_transformed_group() {
        let (mut d, v) = nested();
        d.enter(0);
        add_box(&mut d, 20.0);
        let before = world_verts(&d);
        let f = d.model.faces().map(|f| f.0).collect();
        let i = d.make_group(&f, &set([]), &set([0]), false, "G").unwrap();
        // Parallel to the active axes, whatever those are in the world.
        assert_eq!(d.insts[i].xf.matrix3, glam::DMat3::IDENTITY);
        assert_eq!(world_verts(&d), before);
        near(total(&d), v + 1.5);
    }

    #[test]
    fn transforms_survive_saving() {
        let (mut d, _) = nested();
        let before = world_verts(&d);
        d.enter(0);
        let s = d.to_json().unwrap();
        assert!(s.starts_with(r#"{"version":3"#));
        assert_eq!(world_verts(&Doc::from_json(&s).unwrap()), before);
        // Version 2 stored a translation only.
        let m = serde_json::to_string(&grouped(false).defs[1].model).unwrap();
        let file = |v: u32, inst: &str| {
            let e = r#"{"verts":[],"edges":[],"faces":[]}"#;
            Doc::from_json(&format!(
                r#"{{"version":{v},"defs":[{{"name":"","model":{e},"insts":[{{"def":1,{inst}}}]}},{{"name":"G","model":{m}}}]}}"#
            ))
        };
        let old = file(2, r#""at":[7,0,0]"#).unwrap();
        assert_eq!(old.insts[0].xf, shift(7.));
        assert_eq!(total(&old), 1.0);
        assert!(file(3, r#""xf":[1,0,0,0,1,0,0,0,1,7,0,0]"#).is_ok());
        for bad in [r#""xf":[1,0,0,0,1,0,0,0,0,7,0,0]"#, r#""xf":[1,0,0]"#, r#""name":0"#] {
            assert!(file(3, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn colours_and_hiding_are_per_instance() {
        let (mut d, _) = nested();
        let (red, blue) = (Some([255, 0, 0].into()), Some([0, 0, 255].into()));
        d.enter(0);
        d.paint_insts(&set([1]), blue);
        d.hide_insts(&set([1]), d.last_hidden() + 1);
        d.exit();
        d.paint_insts(&set([0]), red);
        let looks = |d: &Doc| {
            let mut v = vec![];
            d.visit_rest(&mut |m, _, _, l| if !m.is_empty() { v.push((l.color, l.hidden)) });
            v
        };
        assert_eq!(looks(&d), [(red, false), (blue, true)]);
        let mut d = Doc::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(looks(&d), [(red, false), (blue, true)]);
        let colours: Vec<_> = d.painted().iter().filter_map(|(m, _)| Some(m.faces().next()?.1.color.front)).collect();
        assert_eq!(colours, [red, blue]);
        d.enter(0);
        assert_eq!(d.look(), Look { color: red, ..Look::default() });
        assert_eq!(d.last_hidden(), 1);
        d.unhide_since(1);
        assert_eq!(d.last_hidden(), 0);
        d.exit();
        // Exploding hands the colour down.
        d.explode(&set([0]));
        assert_eq!([d.insts[0].color, d.insts[1].color], [red, blue]);
        d.explode(&set([0, 1]));
        assert_eq!(d.model.faces().filter(|(_, f)| f.color.front == red).count(), 6);
        assert_eq!(d.model.faces().filter(|(_, f)| f.color.front == blue).count(), 6);
    }

    #[test]
    fn flattening_an_instance_is_refused() {
        let mut d = grouped(false);
        let before = d.insts.clone();
        assert!(!d.transform_insts(&set([0]), &DAffine3::from_scale(dvec3(1., 1., 0.))));
        assert_eq!(d.insts, before);
    }
}
