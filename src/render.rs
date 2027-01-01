//! What there is to draw and pick: the document flattened into world coordinates. `gl` draws it.

pub mod cut;

use crate::doc::Look;
use crate::frame::{mirrored, normal_matrix};
use crate::geom::Plane;
use crate::material::{Materials, Paint, Paints, Uv};
use crate::model::{Face, Model};
use crate::note::{Note, What};
use crate::section::{SectionLook, Shown, hides};
use glam::{DAffine3, DVec2, DVec3, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Edge(u32),
    Face(u32),
    /// A group or component instance.
    Inst(u32),
    /// A guide, dimension or text.
    Note(u32),
    /// A section plane of the group being edited.
    Section(u32),
    /// Geometry outside the group being edited; visible but not selectable.
    Outside,
}

/// Added to the flags of faces that are drawn before others in the same place.
pub const HELD: f32 = 0.4;

/// One batch of geometry in world coordinates: packed vertex streams plus data for picking and snapping.
#[derive(Default)]
pub struct Scene {
    pub rev: u64,
    /// Work out the outlines of smooth surfaces and solids; costs time while building only.
    pub outlines: bool,
    /// position, normal, rgba, flags (1 painted in front, 2 selected, 4 outside the group being edited, 8 hidden,
    /// 16 always in its own colour, 32 painted behind, 64 seen only from the painted side) plus 128
    /// times the number of the picture and maybe `HELD`, and the place on the picture,
    /// one copy of which is 1 × 1
    pub tris: Vec<u32>,
    /// The same for what can be seen through.
    pub clear: Vec<u32>,
    /// Those the paints refer to. Pictures are numbered from 1 in their order in it.
    pub materials: Arc<Materials>,
    /// See `line`.
    pub lines: Vec<u32>,
    pub pick: Vec<(Item, [DVec3; 3])>,
    /// Snap targets that do not belong to the active model.
    pub verts: Vec<(Item, DVec3)>,
    pub edges: Vec<(Item, DVec3, DVec3, bool)>,
    /// For each of `edges` the curve it belongs to, or 0.
    pub curves: Vec<u32>,
    next_curve: u32,
    /// What there is to see and snap to of the active model.
    pub own_verts: Vec<(u32, DVec3)>,
    pub own_edges: Vec<(u32, DVec3, DVec3)>,
    /// Draw and pick hidden and soft geometry, which is left out otherwise.
    pub show_hidden: bool,
    /// How the instance around the models added next looks.
    pub look: Look,
    pub sections: SectionLook,
    /// Every plane that has cut something off.
    pub cut_by: Vec<Plane>,
    /// The section planes drawn.
    pub planes: Vec<Shown>,
    pub bounds: Option<(DVec3, DVec3)>,
    /// Tags whose things are left out.
    pub off: HashSet<u32>,
    /// Paint everything in the colour of its tag.
    pub tag_colors: Option<HashMap<u32, [u8; 3]>>,
    /// Lines without ends, as very long segments.
    pub guides: Vec<(Item, DVec3, DVec3)>,
    /// Dimensions and texts, whose writing is added on the screen.
    pub signs: Vec<Sign>,
}

/// A note that has writing.
#[derive(Clone, Debug)]
pub struct Sign {
    pub owner: Item,
    /// With its anchors where they are now.
    pub note: Note,
    pub xf: DAffine3,
    pub picked: bool,
    /// Hidden, and shown all the same.
    pub ghost: bool,
}

/// Half the length of a guide in the world.
const ENDLESS: f64 = 1000.0;
/// Guides, and dimension lines.
const GUIDE: [u8; 4] = [88, 74, 130, 255];
const DRAWN: [u8; 4] = [40, 44, 54, 255];
/// Dimensions that no longer measure what they were made for, and frames of locked groups.
pub const LOST: [u8; 4] = [214, 48, 49, 255];

#[derive(Clone, Copy)]
pub struct Hit {
    pub t: f64,
    pub item: Item,
    pub n: DVec3,
}

pub const SELECTED: [u8; 4] = [25, 90, 255, 255];

/// Edges of hidden geometry that is being shown.
const GHOST: LineLook = LineLook {
    color: [120, 126, 138, 255],
    width: 1.0,
    soft: false,
    curve: false,
    faded: false,
    dotted: true,
    faces: 0,
    normals: [Vec3::ZERO; 2],
};

/// Size of a vertex of `Scene::tris` and of a segment of `Scene::lines`, in 32-bit words.
pub const TRI_WORDS: usize = 10;
pub const LINE_WORDS: usize = 12;

fn rgba(c: [u8; 4]) -> u32 {
    u32::from_ne_bytes(c)
}
fn push3(out: &mut Vec<u32>, p: Vec3) {
    out.extend(p.to_array().map(f32::to_bits));
}
fn shorts(v: [i16; 4]) -> [u32; 2] {
    let pair = |a: i16, b: i16| {
        let ([a, b], [c, d]) = (a.to_ne_bytes(), b.to_ne_bytes());
        u32::from_ne_bytes([a, b, c, d])
    };
    [pair(v[0], v[1]), pair(v[2], v[3])]
}

/// How a segment is drawn. A width of zero leaves width and colour to the style.
#[derive(Clone, Copy, Default)]
pub struct LineLook {
    pub color: [u8; 4],
    pub width: f32,
    /// Shown only where it is part of an outline.
    pub soft: bool,
    /// Part of a curve, whose segments have no ends of their own.
    pub curve: bool,
    /// Outside the group being edited.
    pub faded: bool,
    pub dotted: bool,
    /// Number of faces using it, and the normals of two of them, turned as if both ran the same way along it.
    pub faces: usize,
    pub normals: [Vec3; 2],
}

impl LineLook {
    pub fn fixed(color: [u8; 4], width: f32) -> Self {
        Self { color, width, ..Self::default() }
    }
}

/// Appends start, end, rgba, width, and two times four shorts: a normal with the number of
/// faces, and the other normal with the flags (1 soft, 2 curve, 4 faded, 8 dotted).
pub fn line(out: &mut Vec<u32>, a: DVec3, b: DVec3, l: LineLook) {
    push3(out, a.as_vec3());
    push3(out, b.as_vec3());
    out.extend([rgba(l.color), l.width.to_bits()]);
    let flags = l.soft as i16 | (l.curve as i16) << 1 | (l.faded as i16) << 2 | (l.dotted as i16) << 3;
    for (n, w) in [(l.normals[0], l.faces.min(3) as i16), (l.normals[1], flags)] {
        let [x, y, z] = n.to_array().map(|c| (c * 32767.0) as i16);
        out.extend(shorts([x, y, z, w]));
    }
}

/// The faces beside each edge. Laid out in arrays, since it is rebuilt on every change.
pub struct Sides {
    /// Where the entries of each vertex begin, a vertex holding those edges for which it is the lower one.
    start: Vec<u32>,
    /// Higher vertex, face, and whether the face's contour runs from the lower to the higher one.
    entries: Vec<(u32, u32, bool)>,
}

impl Sides {
    pub fn new(m: &Model) -> Self {
        let around = |f: &mut dyn FnMut(u32, u32, u32, bool)| {
            for (i, face) in m.faces() {
                for l in &face.loops {
                    for k in 0..l.len() {
                        let (a, b) = (l[k], l[(k + 1) % l.len()]);
                        f(a.min(b), a.max(b), i, a < b);
                    }
                }
            }
        };
        let mut start = vec![0u32; m.verts().last().map_or(0, |v| v.0 as usize + 1) + 1];
        around(&mut |low, _, _, _| start[low as usize + 1] += 1);
        for i in 1..start.len() {
            start[i] += start[i - 1];
        }
        let mut next = start.clone();
        let mut entries = vec![(0, 0, false); start.last().map_or(0, |n| *n as usize)];
        around(&mut |low, high, f, forward| {
            let at = &mut next[low as usize];
            entries[*at as usize] = (high, f, forward);
            *at += 1;
        });
        Self { start, entries }
    }
    /// Faces using the edge, and whether their contours run from `a` to `b`.
    pub fn of(&self, a: u32, b: u32) -> impl Iterator<Item = (u32, bool)> + '_ {
        let (low, high) = (a.min(b), a.max(b));
        let r = self.start[low as usize] as usize..self.start[low as usize + 1] as usize;
        self.entries[r].iter().filter(move |e| e.0 == high).map(move |e| (e.1, e.2 == (a < b)))
    }
}

/// A paint as the renderer needs it.
struct Coat {
    rgba: [u8; 4],
    clear: bool,
    skin: Option<Skin>,
}
struct Skin {
    number: u32,
    size: DVec2,
    uv: Option<Uv>,
}

impl Coat {
    fn of(p: Paint, all: &Materials) -> Option<Self> {
        let id = match p {
            Paint::Plain([r, g, b]) => return Some(Self { rgba: [r, g, b, 255], clear: false, skin: None }),
            Paint::Material { id, .. } => id,
        };
        let m = all.get(id)?;
        let [r, g, b] = m.color;
        let skin = m.texture.as_ref().map(|t| Skin { number: all.picture(id), size: t.size.into(), uv: p.uv() });
        Some(Self { rgba: [r, g, b, m.alpha], clear: m.see_through(), skin })
    }
    /// What a face is drawn with, each with the flags for the sides it is for: once, or once
    /// for each side if they differ.
    fn both(p: Paints, all: &Materials) -> Vec<(Option<Self>, u32)> {
        let of = |p: Option<Paint>| p.and_then(|p| Self::of(p, all));
        if p.front == p.back {
            let c = of(p.front);
            let sides = if c.is_some() { 1 | 32 } else { 0 };
            return vec![(c, sides)];
        }
        match (of(p.front), of(p.back)) {
            (Some(f), Some(b)) => vec![(Some(f), 1 | 64), (Some(b), 32 | 64)],
            // Glass on one side is seen through from the other as well.
            (Some(c), None) | (None, Some(c)) if c.clear => vec![(Some(c), 1 | 32)],
            (Some(c), None) => vec![(Some(c), 1)],
            (None, Some(c)) => vec![(Some(c), 32)],
            (None, None) => vec![(None, 0)],
        }
    }
}
impl Skin {
    /// Its number, and the place on the picture of a point of a face.
    fn on(&self, m: &Model, f: &Face) -> (u32, impl Fn(DVec3) -> DVec2 + use<>) {
        let (uv, size) = (self.uv.map_or_else(|| Uv::aligned(f.n), |uv| uv.on(f.n)), self.size);
        // Whole copies are left out, which keeps the numbers small and so exact.
        let off = f.loops[0].iter().map(|&v| uv.at(m.v(v)) / size).fold(DVec2::INFINITY, DVec2::min).floor();
        (self.number, move |p| uv.at(p) / size - off)
    }
}

impl Scene {
    pub fn new(rev: u64) -> Self {
        Self { rev, ..Default::default() }
    }

    pub fn highlight(&mut self, a: DVec3, b: DVec3, locked: bool) {
        line(&mut self.lines, a, b, LineLook::fixed(if locked { LOST } else { SELECTED }, 2.2));
    }

    /// Adds a model placed by `xf`; `owner` is `None` for the active one, whose parts are individually pickable.
    pub fn add(&mut self, m: &Model, xf: &DAffine3, owner: Option<Item>, sel: &HashSet<Item>) {
        let s = self;
        let cuts = std::mem::take(&mut s.look.cuts);
        let from = s.ends();
        let faded = owner == Some(Item::Outside);
        let at = |v: u32| xf.transform_point3(m.v(v));
        let (flip, normals) = (mirrored(xf), normal_matrix(xf));
        let normal = |n: DVec3| (normals * n).normalize_or(DVec3::Z);
        let (off, show_hidden) = (std::mem::take(&mut s.off), s.show_hidden);
        let on = |tag: u32| tag == 0 || !off.contains(&tag);
        let shown = |e: &crate::model::Edge| (show_hidden || e.visible()) && on(e.tag);
        let tag_colors = s.tag_colors.take();
        let mut seen: HashSet<u32> = HashSet::new();
        if m.edges().any(|(_, e)| !shown(e)) {
            seen.extend(m.edges().filter(|(_, e)| shown(e)).flat_map(|(_, e)| [e.a, e.b]));
        } else {
            seen.extend(m.verts().map(|v| v.0));
        }
        // Geometry hidden by its tag does not count for the extents, other hidden geometry does.
        let mut gone: HashSet<u32> = HashSet::new();
        if !off.is_empty() {
            gone.extend(m.edges().filter(|(_, e)| !on(e.tag)).flat_map(|(_, e)| [e.a, e.b]));
            m.edges().filter(|(_, e)| on(e.tag)).for_each(|(_, e)| _ = (gone.remove(&e.a), gone.remove(&e.b)));
        }
        for (i, p) in m.verts().filter(|v| !gone.contains(&v.0)) {
            let p = xf.transform_point3(p);
            s.bounds = Some(s.bounds.map_or((p, p), |(l, h)| (l.min(p), h.max(p))));
            if !seen.contains(&i) {
                continue;
            }
            match owner {
                Some(o) => s.verts.push((o, p)),
                None => s.own_verts.push((i, p)),
            }
        }
        let soft = m.edges().any(|(_, e)| e.soft);
        let sides = (soft || s.outlines).then(|| Sides::new(m));
        let smooth = match &sides {
            Some(sides) if soft => m.smooth_normals(|_, e| sides.of(e.a, e.b), normal),
            _ => HashMap::new(),
        };
        for (i, f) in m.faces() {
            let picked = owner.is_none() && sel.contains(&Item::Face(i));
            // Of hidden faces only the outline is shown, and the face itself while it is selected.
            let ghost = f.hidden > 0 || s.look.hidden;
            if ghost && !s.show_hidden || !on(f.tag) {
                continue;
            }
            let color = match &tag_colors {
                Some(c) => Paints::from(c.get(if f.tag > 0 { &f.tag } else { &s.look.tag }).map(|c| (*c).into())),
                None => f.color.or(s.look.color),
            };
            let coats = Coat::both(color, &s.materials);
            let flags = (picked as u32) << 1 | (faded as u32) << 2 | (ghost as u32) << 3;
            // What is selected, and so what is being moved, is seen where it lies in something else.
            let held = if owner.map_or(picked, |o| sel.contains(&o)) { HELD } else { 0.0 };
            if ghost && !picked {
                for l in &f.loops {
                    (0..l.len()).for_each(|i| line(&mut s.lines, at(l[i]), at(l[(i + 1) % l.len()]), GHOST));
                }
            }
            let flat = normal(f.n);
            let skins: Vec<_> = coats.iter().map(|c| Some(c.0.as_ref()?.skin.as_ref()?.on(m, f))).collect();
            for mut t in m.triangles(f) {
                if flip {
                    t.swap(1, 2);
                }
                s.pick.push((owner.unwrap_or(Item::Face(i)), t.map(at)));
                if ghost && !picked {
                    continue;
                }
                for ((coat, sides), skin) in coats.iter().zip(&skins) {
                    let out = if coat.as_ref().is_some_and(|c| c.clear) { &mut s.clear } else { &mut s.tris };
                    let c = coat.as_ref().map_or([0, 0, 0, 255], |c| c.rgba);
                    let flags = flags + sides + 128 * skin.as_ref().map_or(0, |k| k.0);
                    for v in t {
                        push3(out, at(v).as_vec3());
                        push3(out, smooth.get(&(i, v)).copied().unwrap_or(flat).as_vec3());
                        let uv = skin.as_ref().map_or(DVec2::ZERO, |k| k.1(m.v(v))).as_vec2();
                        out.extend([rgba(c), (flags as f32 + held).to_bits(), uv.x.to_bits(), uv.y.to_bits()]);
                    }
                }
            }
        }
        let first_curve = s.next_curve;
        for (i, e) in m.edges().filter(|(_, e)| on(e.tag)) {
            let picked = owner.is_none() && sel.contains(&Item::Edge(i));
            let hidden = e.hidden > 0 || s.look.hidden;
            let shown = s.show_hidden || !(hidden || e.soft);
            let (a, b) = (at(e.a), at(e.b));
            if shown {
                match owner {
                    Some(o) => {
                        s.edges.push((o, a, b, e.curve));
                        let curve = if e.group > 0 { first_curve.saturating_add(e.group) } else { 0 };
                        s.curves.push(curve);
                        s.next_curve = s.next_curve.max(curve);
                    }
                    None => s.own_edges.push((i, a, b)),
                }
            }
            let picked = picked && shown;
            if shown && !picked && (hidden || e.soft) {
                line(&mut s.lines, a, b, GHOST);
            }
            // A soft edge may still be part of an outline.
            if !picked && (hidden || e.soft && !s.outlines) {
                continue;
            }
            let mut l = LineLook { soft: e.soft, curve: e.curve, faded, ..LineLook::default() };
            if picked {
                (l.color, l.width) = (SELECTED, 2.6);
            }
            if let (true, Some(sides)) = (s.outlines, &sides) {
                for (f, forward) in sides.of(e.a, e.b) {
                    let Some(f) = m.face(f).filter(|f| f.hidden == 0 && on(f.tag)) else { continue };
                    if let Some(n) = l.normals.get_mut(l.faces) {
                        *n = normal(f.n).as_vec3() * if forward { 1.0 } else { -1.0 };
                    }
                    l.faces += 1;
                }
            }
            line(&mut s.lines, a, b, l);
        }
        if s.sections.cuts && m.verts().any(|v| cuts.iter().any(|pl| hides(pl, xf.transform_point3(v.1)))) {
            s.cut_since(&from, &cuts);
            let new: Vec<Plane> = cuts.iter().filter(|pl| !s.cut_by.contains(pl)).copied().collect();
            s.cut_by.extend(new);
            if !s.look.hidden {
                s.show_cuts(m, xf, &cuts, owner);
            }
        }
        s.look.cuts = cuts;
        (s.off, s.tag_colors) = (off, tag_colors);
    }

    /// Adds a note placed by `xf`, its anchors where they are now.
    pub fn add_note(&mut self, note: Note, xf: DAffine3, owner: Item, picked: bool) {
        let ghost = note.hidden > 0 || self.look.hidden;
        if ghost && !self.show_hidden || self.off.contains(&note.tag) {
            return;
        }
        let color = match &note {
            _ if picked => SELECTED,
            n if n.lost() => LOST,
            n if n.is_guide() => GUIDE,
            _ => DRAWN,
        };
        let pale = ghost || owner == Item::Outside;
        let look = LineLook { dotted: note.is_guide() || ghost, ..LineLook::fixed(if pale { [150, 150, 165, 255] } else { color }, if picked { 2.2 } else { 1.2 }) };
        let at = |p: DVec3| xf.transform_point3(p);
        match note.what {
            What::Line { p, d } => {
                let (p, d) = (at(p), xf.transform_vector3(d).normalize_or_zero());
                // In parts, because coordinates are less precise the larger they are.
                let cuts = [-ENDLESS, -ENDLESS / 30.0, -1.0, 1.0, ENDLESS / 30.0, ENDLESS];
                cuts.windows(2).for_each(|w| line(&mut self.lines, p + d * w[0], p + d * w[1], look));
                self.guides.push((owner, p - d * ENDLESS, p + d * ENDLESS));
                return;
            }
            What::Point { p, from } => {
                self.verts.push((owner, at(p)));
                if let Some(q) = from {
                    line(&mut self.lines, at(q), at(p), look);
                    self.edges.push((owner, at(q), at(p), false));
                    self.curves.push(0);
                }
            }
            _ => {}
        }
        for [a, b] in note.lines() {
            line(&mut self.lines, at(a), at(b), look);
        }
        self.signs.push(Sign { owner, note, xf, picked, ghost });
    }

    pub fn raycast(&self, ray: &crate::geom::Ray, skip: impl Fn(Item) -> bool) -> Option<Hit> {
        let mut best: Option<(f64, usize)> = None;
        for (i, (item, [a, b, c])) in self.pick.iter().enumerate() {
            if let Some(t) = ray.triangle(*a, *b, *c)
                && best.is_none_or(|x| t < x.0)
                && !skip(*item)
            {
                best = Some((t, i));
            }
        }
        best.map(|(t, i)| {
            let (item, [a, b, c]) = self.pick[i];
            Hit { t, item, n: (b - a).cross(c - a).normalize_or(DVec3::Z) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DQuat, dvec3};

    /// What the vertex shader decides for a segment, seen along `view` in parallel projection.
    fn is_outline(words: &[u32], view: Vec3) -> bool {
        let bytes: Vec<u8> = words[8..12].iter().flat_map(|w| w.to_ne_bytes()).collect();
        let s: Vec<f32> = bytes.chunks(2).map(|b| i16::from_ne_bytes([b[0], b[1]]) as f32).collect();
        let side = |k: usize| Vec3::new(s[k], s[k + 1], s[k + 2]).dot(view);
        match s[3] {
            0.0 | 1.0 => true,
            2.0 => side(0) * side(4) > 0.0,
            _ => false,
        }
    }
    fn scene(m: &Model, xf: &DAffine3, outlines: bool, show_hidden: bool) -> Scene {
        let mut s = Scene { outlines, show_hidden, ..Scene::new(1) };
        s.add(m, xf, None, &HashSet::new());
        s
    }
    fn outlines(m: &Model, xf: &DAffine3, view: DVec3) -> usize {
        let s = scene(m, xf, true, false);
        s.lines.chunks(LINE_WORDS).filter(|l| is_outline(l, view.as_vec3())).count()
    }
    fn prism(n: usize) -> Model {
        let mut m = Model::default();
        let p = |i: usize| {
            let a = std::f64::consts::TAU * i as f64 / n as f64 + 0.1;
            dvec3(a.cos(), a.sin(), 0.0)
        };
        m.draw(&(0..n).map(|i| (p(i), p(i + 1))).collect::<Vec<_>>(), n > 4);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 2.0);
        assert!(m.volume().is_some());
        m
    }

    #[test]
    fn outlines_are_the_silhouette() {
        // A box seen from a corner has a hexagonal outline, wherever its normals point.
        let mut m = prism(4);
        let view = dvec3(0.4, 0.8, 0.5);
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, view), 6);
        let f = m.faces().next().unwrap().0;
        m.reverse(f);
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, view), 6);
        let xf = DAffine3::from_scale_rotation_translation(dvec3(-1., 2., 0.7), DQuat::from_rotation_x(0.3), DVec3::X);
        assert_eq!(outlines(&m, &xf, view), 6);
    }

    #[test]
    fn a_cylinder_has_two_side_lines() {
        let m = prism(24);
        let s = scene(&m, &DAffine3::IDENTITY, true, false);
        let soft = |l: &&[u32]| l[2] != l[5];
        assert_eq!(s.lines.chunks(LINE_WORDS).filter(soft).count(), 24);
        let sides = s.lines.chunks(LINE_WORDS).filter(soft).filter(|l| is_outline(l, Vec3::X));
        assert_eq!(sides.count(), 2);
        // Without outlines the soft edges are not even there.
        let s = scene(&m, &DAffine3::IDENTITY, false, false);
        assert_eq!(s.lines.len() / LINE_WORDS, 48);
    }

    #[test]
    fn hidden_geometry_has_no_outline_and_casts_nothing() {
        let all = |s: &Scene| (s.tris.len() / TRI_WORDS / 3, s.lines.len() / LINE_WORDS, s.pick.len());
        let ghosts = |s: &Scene| s.lines.chunks(LINE_WORDS).filter(|l| l[6] == rgba(GHOST.color)).count();
        let mut m = prism(4);
        let top = m.faces().find(|(_, f)| f.n.z > 0.5).unwrap().0;
        m.hide_faces([top], 1);
        let s = scene(&m, &DAffine3::IDENTITY, true, false);
        assert_eq!(all(&s), (10, 12, 10));
        // All of the hole's rim is an outline now, not only the two edges on the silhouette.
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, dvec3(0.4, 0.8, 0.5)), 6 + 2);
        let s = scene(&m, &DAffine3::IDENTITY, true, true);
        assert_eq!((all(&s), ghosts(&s)), ((10, 16, 12), 4));

        // A hidden seam is gone even where it would be on the silhouette; shown, it is dashed only.
        let mut m = prism(24);
        let seam = m.edges().find(|(_, e)| e.soft).unwrap().0;
        m.hide_edges([seam], 1);
        assert_eq!(all(&scene(&m, &DAffine3::IDENTITY, true, false)).1, 71);
        let s = scene(&m, &DAffine3::IDENTITY, true, true);
        assert_eq!((all(&s).1, ghosts(&s)), (48 + 24 + 23, 24));
    }

    #[test]
    fn loose_edges_are_outlines_and_folds_are_not() {
        let mut m = Model::default();
        m.draw(&[(DVec3::ZERO, DVec3::X)], false);
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, DVec3::Z), 1);
        // A square split by a line: the split is no outline from either side.
        let q = [DVec3::ZERO, DVec3::X, dvec3(1., 1., 0.), DVec3::Y];
        m.draw(&(0..4).map(|i| (q[i], q[(i + 1) % 4])).collect::<Vec<_>>(), false);
        m.draw(&[(q[0], q[2])], false);
        assert_eq!(m.faces().count(), 2);
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, DVec3::Z), 4);
        assert_eq!(outlines(&m, &DAffine3::IDENTITY, -DVec3::Z), 4);
    }

    #[test]
    fn what_is_selected_comes_before_others_in_the_same_place() {
        let mut m = Model::default();
        let p = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| DVec3::new(x, y, 0.));
        m.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
        let face = Item::Face(m.faces().next().unwrap().0);
        for (owner, sel, held) in [
            (None, face, true), (None, Item::Inst(0), false), (Some(Item::Inst(0)), Item::Inst(0), true), (Some(Item::Inst(1)), Item::Inst(0), false),
        ] {
            let mut s = Scene::new(1);
            s.add(&m, &DAffine3::IDENTITY, owner, &HashSet::from([sel]));
            assert!(s.tris.len() == 6 * TRI_WORDS);
            let part = if held { HELD } else { 0.0 };
            assert!(s.tris.chunks(TRI_WORDS).all(|v| (f32::from_bits(v[7]).fract() - part).abs() < 1e-5));
        }
    }
}
