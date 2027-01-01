//! Definitions of a .skp file as ours: geometry in metres, welded, and everything in it.

use super::paint::{INCH, Paints};
use super::{Loss, MOST_TEXT, Report, clean};
use crate::doc::{Inst, Part};
use crate::frame::usable;
use crate::geom::{EPS, newell, triangulate};
use crate::import::{MOST_DEPTH, Trouble};
use crate::model::{Model, NewEdge, NewFace};
use crate::note::{Anchor, Note, What};
use crate::section::{Section, Sections};
use glam::{DAffine3, DMat3, DVec2, DVec3};
use openskp::CoEdge;
use openskp::model::{Definition, Face, Instance, SkpModel};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

/// Vertices, edges and faces over all definitions.
const MOST_ELEMENTS: usize = 6_000_000;
/// Groups and faces counting every copy.
const MOST_PLACED: [u64; 2] = [500_000, 20_000_000];
/// Further away than that, coordinates lose the precision that modelling needs.
const FAR: f64 = 20_000.0;

/// What a scene of the file can hide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Edge(u32),
    Face(u32),
    /// An instance by its key.
    Inst(u32),
    Plane(u32),
}

pub struct Builder<'a> {
    m: &'a SkpModel,
    /// Written by version 2020 or an older one.
    old: bool,
    pub paints: Paints<'a>,
    pub report: Report,
    /// Our tags by the name and the number the file has for them.
    pub tags: HashMap<String, u32>,
    pub tag_numbers: HashMap<i64, u32>,
    pub locked: HashSet<i64>,
    /// The file's lasting numbers of what scenes hide, and where that is.
    pub wanted: HashSet<i64>,
    pub found: Vec<(i64, usize, Target)>,
    pub parts: Vec<Part>,
    /// Groups and faces in each part with everything nested in it.
    placed: Vec<[u64; 2]>,
    /// Number in the file and the name of a group's copy → our part.
    done: HashMap<(i64, &'a str), usize>,
    /// Definitions being converted, outermost first.
    open: Vec<i64>,
    elements: usize,
    /// Axes of the camera the file was saved with, which some texts are placed by.
    pub screen: [DVec3; 2],
    /// Moves the scene to the origin if it is very far away.
    pub moved: DVec3,
    sections: u32,
    /// Section planes' numbers in the file → ours.
    pub planes: HashMap<i64, u32>,
}

pub fn point(p: openskp::Vec3) -> DVec3 {
    DVec3::from_array(p) * INCH
}

impl<'a> Builder<'a> {
    pub fn new(m: &'a SkpModel, old: bool) -> Self {
        Self {
            m,
            old,
            paints: Paints::new(m),
            report: Report::default(),
            tags: HashMap::new(),
            tag_numbers: HashMap::new(),
            locked: HashSet::new(),
            wanted: HashSet::new(),
            found: vec![],
            parts: vec![],
            placed: vec![],
            done: HashMap::new(),
            open: vec![],
            elements: 0,
            screen: [DVec3::X, DVec3::Z],
            moved: DVec3::ZERO,
            sections: 0,
            planes: HashMap::new(),
        }
    }

    /// Converts everything the scene holds. `tell` is given the share that is done.
    pub fn all(&mut self, tell: &dyn Fn(f32)) -> Result<(), Trouble> {
        let root = self.m.root();
        self.moved = away(root);
        if self.moved != DVec3::ZERO {
            self.report.moved = Some(self.moved.length());
        }
        // The scene is the first part, but known last.
        self.parts.push(empty(String::new(), false));
        self.placed.push([0; 2]);
        let part = self.part(root, String::new(), false, tell)?;
        self.parts[0] = part;
        Ok(())
    }

    fn part(&mut self, d: &'a Definition, name: String, component: bool, tell: &dyn Fn(f32)) -> Result<Part, Trouble> {
        let top = self.open.is_empty();
        // The scene is part 0, the others go to the end once they are complete; what is
        // found in them has to wait for that number.
        let shift = if top { self.moved } else { DVec3::ZERO };
        let mut out = empty(name, component);
        let mut found = vec![];
        out.model = self.mesh(d, shift, &mut found)?;
        let mut placed = [0u64, out.model.faces().count() as u64];
        self.open.push(d.id);
        for (k, i) in d.instances.iter().enumerate() {
            if top {
                tell(k as f32 / d.instances.len() as f32);
            }
            let Some((def, mut inst)) = self.place(i, shift, tell)? else { continue };
            if let Some(id) = i.id.filter(|id| self.wanted.contains(id)) {
                inst.key = out.insts.len() as u32 + 1;
                found.push((id, Target::Inst(inst.key)));
            }
            for (sum, n) in placed.iter_mut().zip([self.placed[def][0] + 1, self.placed[def][1]]) {
                *sum = sum.saturating_add(n);
            }
            if placed[0] > MOST_PLACED[0] || placed[1] > MOST_PLACED[1] {
                return Err(Trouble::TooLarge);
            }
            out.insts.push(inst);
        }
        self.open.pop();
        out.notes = self.notes(d, shift);
        out.sections = self.sections(d, shift, &out, &mut found);
        let at = if top { 0 } else { self.parts.len() };
        self.found.extend(found.into_iter().map(|(id, t)| (id, at, t)));
        if top { self.placed[0] = placed } else { self.placed.push(placed) }
        Ok(out)
    }

    /// The part and place of an instance, if it can be had.
    fn place(&mut self, i: &'a Instance, shift: DVec3, tell: &dyn Fn(f32)) -> Result<Option<(usize, Inst)>, Trouble> {
        let Some(child) = i.ref_idx.and_then(|r| self.m.definitions.get(&r)) else {
            self.report.add(Loss::Missing, 1);
            return Ok(None);
        };
        if self.open.contains(&child.id) || self.open.len() >= MOST_DEPTH {
            self.report.add(Loss::Nested, 1);
            return Ok(None);
        }
        let Some(mut xf) = affine(&i.matrix).filter(usable) else {
            self.report.add(Loss::Flat, 1);
            return Ok(None);
        };
        xf.translation += shift;
        // SketchUp names each copy of a group; here the definition has the name.
        let group = i.is_group || child.is_group || child.is_image;
        let own = if group { i.name.as_str() } else { "" };
        let def = match self.done.get(&(child.id, own)) {
            Some(d) => *d,
            None => {
                let name = clean(if own.is_empty() { &child.name } else { own });
                let part = self.part(child, name, !group, tell)?;
                self.parts.push(part);
                self.done.insert((child.id, own), self.parts.len() - 1);
                self.parts.len() - 1
            }
        };
        if !group && !i.name.is_empty() && i.name != child.name {
            self.report.add(Loss::Names, 1);
        }
        let inst = Inst {
            color: self.paints.of(i.material_id, &mut self.report),
            hidden: i.hidden as u32,
            tag: self.tag(&i.layer, None),
            locked: i.id.is_some_and(|id| self.locked.contains(&id)),
            ..Inst::new(def, xf)
        };
        Ok(Some((def, inst)))
    }

    fn tag(&self, name: &str, number: Option<i64>) -> u32 {
        let by_number = || self.tag_numbers.get(&number?);
        self.tags.get(name).or_else(by_number).copied().unwrap_or(0)
    }

    // ---- geometry --------------------------------------------------------------------------

    fn mesh(&mut self, d: &Definition, shift: DVec3, found: &mut Vec<(i64, Target)>) -> Result<Model, Trouble> {
        self.elements = self.elements.saturating_add(d.vertices.len() + d.edges.len() + d.faces.len());
        if self.elements > MOST_ELEMENTS {
            return Err(Trouble::TooLarge);
        }
        let mut verts = vec![];
        let ids = weld(d, shift, &mut verts);

        // One edge for each pair of corners.
        let mut edges: Vec<NewEdge> = vec![];
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        let (mut hidden, mut tagged) = (vec![], vec![]);
        let mut curves: HashMap<i64, u32> = HashMap::new();
        for e in d.edges.values() {
            let (Some(&a), Some(&b)) = (ids.get(&e.v1_id), ids.get(&e.v2_id)) else {
                self.report.add(Loss::Edges, 1);
                continue;
            };
            if a == b {
                continue;
            }
            let next = curves.len() as u32 + 1;
            let curve = e.curve_id.map_or(0, |c| *curves.entry(c).or_insert(next));
            // Smooth and hidden is how older versions wrote soft.
            let soft = e.soft || e.hidden && e.smooth;
            let k = match at.entry((a.min(b), a.max(b))) {
                Entry::Vacant(v) => {
                    v.insert(edges.len());
                    edges.push(NewEdge { ends: [a, b], soft, curve });
                    hidden.push(e.hidden);
                    tagged.push(self.tag(&e.layer, e.layer_id));
                    edges.len() - 1
                }
                Entry::Occupied(o) => {
                    let k = *o.get();
                    edges[k].soft &= soft;
                    edges[k].curve = edges[k].curve.max(curve);
                    hidden[k] &= e.hidden;
                    k
                }
            };
            self.want(e.persistent_id, Target::Edge(k as u32), found);
        }

        let mut faces: Vec<NewFace> = vec![];
        let (mut out_of_sight, mut tags) = (vec![], vec![]);
        for f in d.faces.values() {
            let Some((mut loops, n)) = contours(d, f, &ids, &verts) else {
                self.report.add(Loss::Faces, 1);
                continue;
            };
            let color = self.paints.face(f, n, &loops, &verts, shift, &mut self.report);
            let first = faces.len();
            if flat(&mut loops, n, &verts) {
                faces.push(NewFace { loops, n, color });
            } else {
                self.report.add(Loss::Bent, 1);
                for t in triangles(&loops, n, &verts) {
                    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                        at.entry((a.min(b), a.max(b))).or_insert_with(|| {
                            edges.push(NewEdge { ends: [a, b], soft: true, curve: 0 });
                            hidden.push(false);
                            tagged.push(0);
                            edges.len() - 1
                        });
                    }
                    let n = newell(&t.map(|v| verts[v as usize])).normalize();
                    faces.push(NewFace { loops: vec![t.to_vec()], n, color });
                }
            }
            for k in first..faces.len() {
                if f.hidden {
                    out_of_sight.push(k as u32);
                }
                tags.push(self.tag(&f.layer, f.layer_id));
                self.want(f.persistent_id, Target::Face(k as u32), found);
            }
        }

        // What came out of the file has been checked above, so that a refusal means a flaw here.
        let mut m = Model::assemble(verts, edges, faces).map_err(|_| Trouble::Damaged)?;
        m.hide_edges((0..hidden.len() as u32).filter(|i| hidden[*i as usize]), 1);
        m.hide_faces(out_of_sight, 1);
        let mut by_tag: HashMap<u32, [HashSet<u32>; 2]> = HashMap::new();
        for (k, list) in [tags, tagged].into_iter().enumerate() {
            for (i, t) in list.into_iter().enumerate().filter(|x| x.1 > 0) {
                by_tag.entry(t).or_default()[k].insert(i as u32);
            }
        }
        for (t, [f, e]) in by_tag {
            m.set_tag(&f, &e, t);
        }
        Ok(m)
    }
    fn want(&self, id: u64, t: Target, found: &mut Vec<(i64, Target)>) {
        if id != 0 && self.wanted.contains(&(id as i64)) {
            found.push((id as i64, t));
        }
    }

    // ---- notes and planes --------------------------------------------------------------------

    fn notes(&mut self, d: &Definition, shift: DVec3) -> Vec<Note> {
        let at = |p| point(p) + shift;
        let mut out = vec![];
        let mut add = |what: What, hidden: bool, tag: u32| {
            let sound = match &what {
                What::Line { p, d } => p.is_finite() && (d.length() - 1.0).abs() < 1e-6,
                What::Point { p, from } => p.is_finite() && from.is_none_or(|q| q.is_finite()),
                What::Linear { ends: [a, b], off, .. } => a.p.is_finite() && b.p.is_finite() && off.is_finite() && a.p.distance(b.p) > EPS,
                What::Label { at, off, .. } => at.p.is_finite() && off.is_finite(),
                What::Screen { at, .. } => at.iter().all(|x| x.is_finite()),
                What::Round { .. } => false,
            };
            if sound {
                out.push(Note { what, hidden: hidden as u32, tag });
            }
            sound
        };
        let mut lost = 0;
        for g in &d.construction_lines {
            let what = match (g.start, g.end) {
                (Some(a), Some(b)) => What::Point { p: at(b), from: Some(at(a)) },
                _ => What::Line { p: at(g.point), d: DVec3::from_array(g.direction).normalize_or_zero() },
            };
            lost += !add(what, g.hidden, self.tag(&g.layer, None)) as usize;
        }
        for g in &d.construction_points {
            lost += !add(What::Point { p: at(g.position), from: None }, g.hidden, self.tag(&g.layer, None)) as usize;
        }
        for x in &d.dimensions {
            let what = x.a.zip(x.b).map(|(a, b)| {
                let (a, b) = (at(a), at(b));
                let (off, along) = aside(x, b - a, self.old);
                What::Linear { ends: [a, b].map(Anchor::free), off, along, text: cut(&x.text) }
            });
            lost += !what.is_some_and(|w| add(w, x.hidden, self.tag(&x.layer, None))) as usize;
        }
        for x in &d.texts {
            let what = if x.leader_type == 0 {
                x.screen_position.map(|[u, v]| What::Screen { at: [u, v].map(|x| x.clamp(0.0, 1.0) as f32), text: cut(&x.text) })
            } else {
                x.point.map(|p| {
                    let v = point(x.leader.unwrap_or_default());
                    // By the first kind of leader the text is beside the point as it was seen.
                    let off = if x.leader_type == 1 { self.screen[0] * v.x + self.screen[1] * v.y } else { v };
                    What::Label { at: Anchor::free(at(p)), off, text: cut(&x.text), leader: x.display_leader }
                })
            };
            let what = what.filter(|_| !x.text.trim().is_empty());
            lost += !what.is_some_and(|w| add(w, x.hidden, self.tag(&x.layer, None))) as usize;
        }
        self.report.add(Loss::Notes, lost);
        out
    }

    fn sections(&mut self, d: &Definition, shift: DVec3, part: &Part, found: &mut Vec<(i64, Target)>) -> Sections {
        let mut out = Sections::default();
        let middle = part.model.bounds().map_or(shift, |(lo, hi)| (lo + hi) * 0.5);
        for s in &d.section_planes {
            let [a, b, c, e] = s.plane;
            let v = DVec3::new(a, b, c);
            let Some(n) = v.try_normalize().filter(|_| e.is_finite()) else { continue };
            // The file's normal points to what is kept.
            let on = -n * (e / v.length() * INCH) + shift;
            self.sections += 1;
            let id = self.sections;
            if let Some(p) = s.id {
                self.planes.insert(p, id);
                self.want(p as u64, Target::Plane(id), found);
                if d.active_section_plane_id == Some(p) {
                    out.active = Some(out.list.len());
                }
            }
            let (name, symbol) = (clean(&s.name), clean(&s.label));
            out.list.push(Section {
                id,
                name: if name.is_empty() { format!("Kesit {id}") } else { name },
                symbol: if symbol.is_empty() { id.to_string() } else { symbol.chars().take(3).collect() },
                p: middle - n * (middle - on).dot(n),
                n: -n,
                hidden: s.hidden as u32,
                tag: self.tag(&s.layer, None),
            });
        }
        out
    }
}

fn empty(name: String, component: bool) -> Part {
    Part { name, component, model: Model::default(), insts: vec![], notes: vec![], sections: Sections::default() }
}
fn cut(text: &str) -> String {
    let mut n = text.len().min(MOST_TEXT);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    text[..n].replace("\r\n", "\n").replace('\r', "\n")
}

/// Where the line of a dimension is, from the middle of what it measures, and the
/// direction it measures in when that is not simply from end to end.
fn aside(x: &openskp::model::Dimension, across: DVec3, old: bool) -> (DVec3, Option<DVec3>) {
    // The parser calls them the other way round for newer files.
    let n = if old { x.normal } else { x.plane_x };
    let n = n.map_or(DVec3::ZERO, DVec3::from_array);
    let Some(off) = x.offset_vector.map(point) else {
        return (n.cross(across).normalize_or_zero() * x.offset * INCH, None);
    };
    let along = n.cross(off).try_normalize();
    (off, along.filter(|d| d.cross(across.normalize_or_zero()).length() > 1e-6 && d.dot(across).abs() > EPS))
}

/// How far the scene has to be moved to be near the origin.
fn away(root: &Definition) -> DVec3 {
    let places = root.instances.iter().filter_map(|i| affine(&i.matrix)).map(|x| x.translation);
    let all = root.vertices.values().map(|v| point([v.x, v.y, v.z])).chain(places).filter(|p| p.is_finite());
    let (lo, hi) = all.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let middle = (lo + hi) * 0.5;
    // In whole metres, which keeps the last digits as they are.
    if middle.is_finite() && middle.length() > FAR { -middle.round() } else { DVec3::ZERO }
}

/// The corners in metres, those closer than can be told apart here made one.
fn weld(d: &Definition, shift: DVec3, out: &mut Vec<DVec3>) -> HashMap<i64, u32> {
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut ids = HashMap::with_capacity(d.vertices.len());
    for v in d.vertices.values() {
        let p = point([v.x, v.y, v.z]) + shift;
        // Beyond this the grid ends, and any sensible model.
        if !p.is_finite() || p.abs().max_element() > 1e9 {
            continue;
        }
        let c = (p / EPS).floor().to_array().map(|x| x as i64);
        let near = (0..27).find_map(|k| {
            let q = [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1];
            grid.get(&q)?.iter().copied().find(|&i| out[i as usize].distance_squared(p) < EPS * EPS)
        });
        let i = near.unwrap_or_else(|| {
            out.push(p);
            let i = out.len() as u32 - 1;
            grid.entry(c).or_default().push(i);
            i
        });
        ids.insert(v.id, i);
    }
    ids
}

/// Contours of a face, the outer one counter-clockwise and holes clockwise around the
/// normal that comes with them.
fn contours(d: &Definition, f: &Face, ids: &HashMap<i64, u32>, verts: &[DVec3]) -> Option<(Vec<Vec<u32>>, DVec3)> {
    let mut out: Vec<(Vec<u32>, DVec3)> = vec![];
    for (k, l) in f.loops.iter().enumerate() {
        let mut ring = Vec::with_capacity(l.len());
        let ends = |c: &CoEdge| {
            let e = d.edges.get(&c.edge_id)?;
            let (a, b) = (*ids.get(&e.v1_id)?, *ids.get(&e.v2_id)?);
            Some(if c.orientation >= 0 { (a, b) } else { (b, a) })
        };
        for (i, c) in l.iter().enumerate() {
            let (a, b) = ends(c)?;
            if b != ends(&l[(i + 1) % l.len()])?.0 {
                return None;
            }
            if a != b {
                ring.push(a);
            }
        }
        let corners: Vec<DVec3> = ring.iter().map(|v| verts[*v as usize]).collect();
        let area = if corners.len() < 3 { DVec3::ZERO } else { newell(&corners) };
        if area.length() < EPS * EPS {
            if k == 0 {
                return None;
            }
            continue; // A hole that welding closed.
        }
        out.push((ring, area));
    }
    let mut n = out.first()?.1.normalize();
    // The file's own normal tells the front.
    if n.dot(f.normal.map_or(DVec3::ZERO, DVec3::from_array)) < 0.0 {
        n = -n;
    }
    for (k, (ring, area)) in out.iter_mut().enumerate() {
        if (area.dot(n) > 0.0) != (k == 0) {
            ring.reverse();
        }
    }
    Some((out.into_iter().map(|x| x.0).collect(), n))
}

/// Whether a face is flat enough for the modelling here. Its plane goes through its first
/// corner, for which one in the middle of a slight bend is taken.
fn flat(loops: &mut [Vec<u32>], n: DVec3, verts: &[DVec3]) -> bool {
    let o = verts[loops[0][0] as usize];
    let off = |v: u32| (verts[v as usize] - o).dot(n);
    let (lo, hi) = loops.iter().flatten().fold((0.0f64, 0.0f64), |(lo, hi), v| (lo.min(off(*v)), hi.max(off(*v))));
    let bend = |v: u32| (off(v) - lo).max(hi - off(v));
    if bend(loops[0][0]) >= EPS {
        let best = (0..loops[0].len()).min_by(|a, b| bend(loops[0][*a]).total_cmp(&bend(loops[0][*b])));
        loops[0].rotate_left(best.unwrap_or(0));
    }
    bend(loops[0][0]) < EPS
}
fn triangles(loops: &[Vec<u32>], n: DVec3, verts: &[DVec3]) -> Vec<[u32; 3]> {
    let b = crate::geom::Basis::new(verts[loops[0][0] as usize], n);
    let ids: Vec<u32> = loops.iter().flatten().copied().collect();
    let plane: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|v| b.to2(verts[*v as usize])).collect()).collect();
    let all = triangulate(&plane).into_iter().map(|t| t.map(|i| ids[i]));
    all.filter(|t| newell(&t.map(|v| verts[v as usize])).length() > EPS * EPS).collect()
}

/// The file's 13 numbers: three rows, a translation in inches, and a scale of both. Without
/// any it stays where it is.
fn affine(m: &[f64]) -> Option<DAffine3> {
    if m.is_empty() {
        return Some(DAffine3::IDENTITY);
    }
    if m.len() < 12 {
        return None;
    }
    let s = m.get(12).copied().unwrap_or(1.0);
    let rows = DMat3::from_cols_slice(&m[..9]);
    let xf = DAffine3::from_mat3_translation(rows.transpose() * s, DVec3::from_slice(&m[9..12]) * s * INCH);
    xf.is_finite().then_some(xf)
}
