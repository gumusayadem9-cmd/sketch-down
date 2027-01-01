//! Notes in the document: what their anchors hold on to, and keeping them with it.

use super::{Def, Doc, Look, Place};
use crate::geom::{Basis, EPS, Plane, inside};
use crate::model::{Edge, Model};
use crate::note::{Anchor, Hold, Note, What};
use crate::section::hides;
use glam::{DAffine3, DVec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A circle or arc.
#[derive(Clone, Copy, Debug)]
pub struct Round {
    pub centre: DVec3,
    /// Places on it, well apart.
    pub rim: [DVec3; 3],
    pub closed: bool,
}

impl Model {
    /// The circle or arc that a curve approximates, with three of its corners.
    pub fn round(&self, edge: u32) -> Option<(Round, [u32; 3])> {
        let first = self.edge(edge).filter(|e| e.group > 0)?;
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in self.edges().map(|x| x.1).filter(|e| e.group == first.group) {
            next.entry(e.a).or_default().push(e.b);
            next.entry(e.b).or_default().push(e.a);
        }
        // Along the curve, from an end if it has one.
        let end = next.iter().filter(|x| x.1.len() == 1).map(|x| *x.0).min();
        let (mut at, mut line, mut seen) = (end.unwrap_or(first.a), vec![], HashSet::new());
        while seen.insert(at) {
            line.push(at);
            match next[&at].iter().find(|v| !seen.contains(*v)) {
                Some(v) => at = *v,
                None => break,
            }
        }
        let n = line.len();
        if n < 3 || n != next.len() {
            return None;
        }
        let three = [line[0], line[n / 3], line[if end.is_some() { n - 1 } else { 2 * n / 3 }]];
        let [a, b, c] = three.map(|v| self.v(v));
        let (x, y) = (b - a, c - a);
        let m = x.cross(y);
        if m.length() < 1e-12 {
            return None;
        }
        let centre = a + (m.cross(x) * y.length_squared() + y.cross(m) * x.length_squared()) / (2.0 * m.length_squared());
        let (radius, m, rim) = (centre.distance(a), m.normalize(), [a, b, c]);
        let tol = EPS + radius * 1e-6;
        // Later cuts may have put corners onto its sides.
        let on = line.iter().map(|v| self.v(*v)).filter(|p| (p.distance(centre) - radius).abs() < tol && (*p - centre).dot(m).abs() < tol);
        (on.count() >= 3.max(n * 2 / 3)).then_some((Round { centre, rim, closed: end.is_none() }, three))
    }

    /// The corners that give this place, if it is on any of the geometry.
    fn corners_of(&self, p: DVec3) -> Option<Vec<(u32, f64)>> {
        if let Some((v, _)) = self.verts().find(|(_, q)| q.distance(p) < EPS) {
            return Some(vec![(v, 1.0)]);
        }
        let on = self.edges().find_map(|(_, e): (_, &Edge)| {
            let (a, d) = (self.v(e.a), self.v(e.b) - self.v(e.a));
            let t = (p - a).dot(d) / d.length_squared();
            ((0.0..=1.0).contains(&t) && (a + d * t).distance(p) < EPS).then(|| vec![(e.a, 1.0 - t), (e.b, t)])
        });
        on.or_else(|| self.on_face(p)).or_else(|| self.centred(p))
    }
    fn on_face(&self, p: DVec3) -> Option<Vec<(u32, f64)>> {
        self.faces().find_map(|(_, f)| {
            if !self.plane(f).contains(p) {
                return None;
            }
            let b = Basis::new(DVec3::ZERO, f.n);
            let loops: Vec<Vec<_>> = self.loops3(f).iter().map(|l| l.iter().map(|q| b.to2(*q)).collect()).collect();
            if !inside(b.to2(p), loops.iter().map(|l| &l[..])) {
                return None;
            }
            // The triangle it is in, or nearly.
            let parts = self.triangles(f).into_iter().filter_map(|t| Some((t, shares(t.map(|v| self.v(v)), p)?)));
            let (t, w) = parts.max_by(|a, b| least(&a.1).total_cmp(&least(&b.1)))?;
            Some(t.into_iter().zip(w).collect())
        })
    }
    /// Centre of a circle or arc.
    fn centred(&self, p: DVec3) -> Option<Vec<(u32, f64)>> {
        let mut seen = HashSet::new();
        self.edges().filter(|(_, e)| e.group > 0 && seen.insert(e.group)).find_map(|(i, _)| {
            let (r, three) = self.round(i).filter(|(r, _)| r.centre.distance(p) < EPS * 10.0)?;
            Some(three.into_iter().zip(shares(three.map(|v| self.v(v)), r.centre)?).collect())
        })
    }
}

fn least(w: &[f64; 3]) -> f64 {
    w[0].min(w[1]).min(w[2])
}
/// Barycentric coordinates in a triangle.
fn shares([a, b, c]: [DVec3; 3], p: DVec3) -> Option<[f64; 3]> {
    let n = (b - a).cross(c - a);
    let k = n.length_squared();
    if k < 1e-24 {
        return None;
    }
    let v = (p - a).cross(c - a).dot(n) / k;
    let w = (b - a).cross(p - a).dot(n) / k;
    Some([1.0 - v - w, v, w])
}

impl Doc {
    // ---- anchors ----------------------------------------------------------------------

    pub(super) fn notes_of(&self, def: usize) -> &[Note] {
        if def == self.active() { &self.notes } else { &self.defs[def].notes }
    }
    /// Where a hold is now, in the coordinates of `def`.
    fn resolve(&self, def: usize, h: &Hold) -> Option<DVec3> {
        let (m, insts) = self.parts(def);
        match h.path.split_first() {
            Some((key, rest)) => {
                let i = insts.iter().find(|i| i.key == *key)?;
                let p = self.resolve(i.def, &Hold { path: rest.to_vec(), corners: h.corners.clone() })?;
                Some(i.xf.transform_point3(p))
            }
            None => {
                let at = |c: &(u32, f64)| m.has_vertex(c.0).then(|| m.v(c.0) * c.1);
                h.corners.iter().map(at).sum::<Option<DVec3>>().filter(|_| !h.corners.is_empty())
            }
        }
    }
    /// Where an anchor of `def` is now.
    pub fn place(&self, def: usize, a: &Anchor) -> DVec3 {
        a.on.as_ref().and_then(|h| self.resolve(def, h)).unwrap_or(a.p)
    }
    /// The note with its anchors where they are now.
    pub fn note_placed(&self, def: usize, n: &Note) -> Note {
        let mut n = n.clone();
        n.anchors_mut().into_iter().for_each(|a| a.p = self.place(def, a));
        n
    }

    /// Instances, as indices, and corners that give a place in `def`.
    fn find(&self, def: usize, p: DVec3) -> Option<(Vec<usize>, Vec<(u32, f64)>)> {
        let (m, insts) = self.parts(def);
        let own = m.corners_of(p).map(|c| (vec![], c));
        // A corner of a group beats places on edges and faces.
        let all = insts.iter().enumerate().filter_map(|(i, x)| {
            let (mut path, c) = self.find(x.def, x.xf.inverse().transform_point3(p))?;
            path.insert(0, i);
            Some((path, c))
        });
        own.into_iter().chain(all).min_by_key(|(_, c)| c.len())
    }
    /// The circle or arc that runs through a place in the active definition, whichever
    /// group it is in, with its corner nearest to there.
    pub fn round_at(&self, p: DVec3) -> Option<(Round, DVec3)> {
        self.round_in(self.active(), p)
    }
    fn round_in(&self, def: usize, p: DVec3) -> Option<(Round, DVec3)> {
        let (m, insts) = self.parts(def);
        let on = |e: &Edge| {
            let (a, d) = (m.v(e.a), m.v(e.b) - m.v(e.a));
            let t = ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            (a + d * t).distance(p) < EPS
        };
        let own = m.edges().filter(|(_, e)| e.curve && e.group > 0 && on(e)).find_map(|(i, e)| {
            let ends = [m.v(e.a), m.v(e.b)];
            Some((m.round(i)?.0, if ends[0].distance(p) < ends[1].distance(p) { ends[0] } else { ends[1] }))
        });
        own.or_else(|| {
            insts.iter().find_map(|x| {
                let (r, at) = self.round_in(x.def, x.xf.inverse().transform_point3(p))?;
                let out = |p| x.xf.transform_point3(p);
                Some((Round { centre: out(r.centre), rim: r.rim.map(out), closed: r.closed }, out(at)))
            })
        })
    }
    /// An anchor in `def` that holds on to whatever is at `p`.
    pub(super) fn hold(&mut self, def: usize, p: DVec3) -> Option<Hold> {
        let (way, corners) = self.find(def, p)?;
        let (mut at, mut path) = (def, vec![]);
        for i in way {
            let (_, insts) = self.parts(at);
            let (mut key, next) = (insts[i].key, insts[i].def);
            if key == 0 || insts[..i].iter().any(|x| x.key == key) {
                key = insts.iter().map(|x| x.key).max().unwrap_or(0) + 1;
                if at == self.active() {
                    self.insts[i].key = key;
                } else {
                    Arc::make_mut(&mut self.defs[at]).insts[i].key = key;
                }
            }
            path.push(key);
            at = next;
        }
        Some(Hold { path, corners })
    }
    /// An anchor at an active point.
    pub fn anchor(&mut self, p: DVec3) -> Anchor {
        let def = self.active();
        Anchor { p, on: self.hold(def, p), lost: false }
    }
    /// Lets the free anchors of a note hold on to what is where they are.
    fn attach(&mut self, n: &mut Note) {
        for a in n.anchors_mut().into_iter().filter(|a| a.on.is_none() && !a.lost) {
            *a = self.anchor(a.p);
        }
    }

    /// After a change: anchors go where their corners are. Those whose corners were
    /// renumbered, welded or grouped are found again by the place they had; others are lost.
    pub fn relink(&mut self) {
        let welded = self.model.take_welded();
        let active = self.active();
        for def in 0..self.defs.len() {
            if self.notes_of(def).iter().all(|n| n.anchors().is_empty()) {
                continue;
            }
            let mut notes = self.notes_of(def).to_vec();
            for a in notes.iter_mut().flat_map(|n| n.anchors_mut()) {
                let Some(mut h) = a.on.take() else { continue };
                if self.leads_to(def, &h.path) == Some(active) {
                    for c in &mut h.corners {
                        // What it was welded to may have been welded in turn.
                        for _ in 0..welded.len() {
                            match welded.get(&c.0).filter(|_| !self.model.has_vertex(c.0)) {
                                Some(w) => c.0 = *w,
                                None => break,
                            }
                        }
                    }
                }
                match self.resolve(def, &h) {
                    Some(p) => (a.p, a.on) = (p, Some(h)),
                    None => {
                        a.on = self.hold(def, a.p);
                        a.lost = a.on.is_none();
                    }
                }
            }
            if notes != self.notes_of(def) {
                if def == active { self.notes = notes } else { Arc::make_mut(&mut self.defs[def]).notes = notes }
            }
        }
    }
    fn leads_to(&self, def: usize, path: &[u32]) -> Option<usize> {
        path.iter().try_fold(def, |d, key| self.parts(d).1.iter().find(|i| i.key == *key).map(|i| i.def))
    }

    // ---- changing notes -------------------------------------------------------------------

    /// Adds a note, letting its anchors hold on, and returns its number.
    pub fn add_note(&mut self, mut n: Note) -> u32 {
        self.attach(&mut n);
        self.notes.push(n);
        self.notes.len() as u32 - 1
    }
    pub fn hide_notes(&mut self, which: &HashSet<u32>, stamp: u32) {
        for &i in which {
            self.notes.get_mut(i as usize).into_iter().for_each(|n| n.hidden = stamp);
        }
    }
    pub fn remove_notes(&mut self, which: &HashSet<u32>) {
        let mut i = 0;
        self.notes.retain(|_| {
            i += 1;
            !which.contains(&(i - 1))
        });
    }
    /// Removes the guides, in closed groups as well when nothing is being edited.
    /// Returns whether there were any.
    pub fn remove_guides(&mut self) -> bool {
        let n = self.notes.len();
        self.notes.retain(|n| !n.is_guide());
        let mut any = n != self.notes.len();
        if self.path.is_empty() {
            for d in self.defs.iter_mut().filter(|d| d.notes.iter().any(Note::is_guide)) {
                Arc::make_mut(d).notes.retain(|n| !n.is_guide());
                any = true;
            }
        }
        any
    }
    pub fn has_guides(&self) -> bool {
        self.notes.iter().any(Note::is_guide) || self.path.is_empty() && self.defs.iter().any(|d| d.notes.iter().any(Note::is_guide))
    }
    /// Moves notes of `base`, whose geometry has been moved already.
    pub fn transform_notes(&mut self, base: &Doc, which: &HashSet<u32>, xf: &DAffine3) {
        let def = self.active();
        for &i in which {
            let Some(mut n) = base.notes.get(i as usize).map(|n| base.note_placed(def, n)) else { continue };
            n.transform(xf, false, |a| self.place(def, a));
            self.notes[i as usize] = n;
        }
    }
    /// The notes as they are now, holding on to nothing, for putting them elsewhere.
    pub fn loose_notes(&self, which: &HashSet<u32>) -> Vec<Note> {
        let def = self.active();
        let held = self.notes.iter().enumerate().filter(|(i, _)| which.contains(&(*i as u32)));
        held.map(|(_, n)| self.note_placed(def, n).loose()).collect()
    }
    /// Adds loose notes under a transform; they hold on to what is there. Returns their numbers.
    pub fn put_notes(&mut self, notes: &[Note], xf: &DAffine3) -> Vec<u32> {
        let add = |n: &Note| {
            let mut n = n.clone();
            n.transform(xf, true, |a| a.p);
            self.add_note(n)
        };
        notes.iter().map(add).collect()
    }
    /// Moves notes of the active definition into one of its instances.
    pub fn notes_into(&mut self, inst: usize, which: &HashSet<u32>) {
        let loose = self.loose_notes(which);
        if loose.is_empty() {
            return;
        }
        self.remove_notes(which);
        let (def, back) = (self.insts[inst].def, self.insts[inst].xf.inverse());
        for mut n in loose {
            n.transform(&back, true, |a| a.p);
            for a in n.anchors_mut().into_iter().filter(|a| !a.lost) {
                a.on = self.hold(def, a.p);
            }
            Arc::make_mut(&mut self.defs[def]).notes.push(n);
        }
    }

    // ---- seeing notes ------------------------------------------------------------------------

    fn visit_notes_in<'a>(&'a self, def: usize, xf: DAffine3, look: Look, f: &mut dyn FnMut(usize, u32, &'a Note, DAffine3, Look)) {
        let look = look.cut(self.sections_of(def), &xf);
        self.notes_of(def).iter().enumerate().for_each(|(i, n)| f(def, i as u32, n, xf, look.clone()));
        for i in self.parts(def).1 {
            self.visit_notes_in(i.def, xf * i.xf, look.within(i, &self.tags), f);
        }
    }
    /// Whether section planes hide something that a note holds on to. `cuts` are those, in the
    /// world, that are in force where the note is.
    pub fn cut_away(&self, def: usize, n: &Note, xf: &DAffine3, cuts: &[Plane]) -> bool {
        n.anchors().into_iter().filter(|a| a.on.is_some()).any(|a| {
            let p = xf.transform_point3(a.p);
            let (mut d, mut at) = (def, *xf);
            cuts.iter().any(|pl| hides(pl, p))
                || a.on.iter().flat_map(|h| &h.path).any(|key| {
                    let Some(x) = self.parts(d).1.iter().find(|i| i.key == *key) else { return false };
                    (d, at) = (x.def, at * x.xf);
                    self.sections_of(d).cutting().is_some_and(|s| hides(&s.placed(&at), p))
                })
        })
    }
    /// Visits every note, in world coordinates, with the definition it is in, its number there,
    /// and where that is; `None` for the active definition.
    pub fn visit_notes<'a>(&'a self, f: &mut dyn FnMut(usize, u32, &'a Note, DAffine3, Option<Place>, Look)) {
        let (mut d, mut xf, mut look) = (0, self.root, Look::default());
        for &step in &self.path {
            let def: &Def = &self.defs[d];
            look = look.cut(&def.sections, &xf);
            def.notes.iter().enumerate().for_each(|(i, n)| f(d, i as u32, n, xf, Some(Place::Outside), look.clone()));
            for (_, x) in def.insts.iter().enumerate().filter(|(i, _)| *i != step) {
                self.visit_notes_in(x.def, xf * x.xf, look.within(x, &self.tags), &mut |d, i, n, p, l| f(d, i, n, p, Some(Place::Outside), l));
            }
            look = look.within(&def.insts[step], &self.tags);
            xf *= def.insts[step].xf;
            d = def.insts[step].def;
        }
        look = look.cut(&self.sections, &xf);
        self.notes.iter().enumerate().for_each(|(i, n)| f(d, i as u32, n, xf, None, look.clone()));
        for (k, x) in self.insts.iter().enumerate() {
            self.visit_notes_in(x.def, xf * x.xf, look.within(x, &self.tags), &mut |d, i, n, p, l| f(d, i, n, p, Some(Place::Inst(k)), l));
        }
    }
}

impl What {
    /// A guide through `p`; `None` when the direction says nothing.
    pub fn line(p: DVec3, d: DVec3) -> Option<Self> {
        Some(Self::Line { p, d: d.try_normalize()? })
    }
}
