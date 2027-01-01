//! Section planes: planes that hide what lies on one side of them, and the cut they make.

use crate::frame::normal_matrix;
use crate::geom::{EPS, Plane, inside, triangulate};
use crate::model::cross::Points;
use crate::model::{Model, trace};
use crate::render::Item;
use glam::{DAffine3, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Hides everything on the side its normal points to. In the coordinates of the group it is in.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Section {
    /// By which saved scenes know it.
    pub id: u32,
    pub name: String,
    /// A letter or two, shown at its corners.
    pub symbol: String,
    pub p: DVec3,
    pub n: DVec3,
    /// Like `Edge::hidden`; the plane is not shown, but still cuts.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
    /// See `tags`; 0 for none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The section planes of one group. One of them at most cuts.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Sections {
    pub list: Vec<Section>,
    pub active: Option<usize>,
}

impl Sections {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn cutting(&self) -> Option<&Section> {
        self.list.get(self.active?)
    }
    /// Without what a damaged file may contain.
    pub fn checked(mut self) -> Self {
        let on = self.cutting().map(|s| s.id);
        self.list.retain(|s| s.p.is_finite() && (s.n.length() - 1.0).abs() < 1e-6);
        self.active = on.and_then(|id| self.list.iter().position(|s| s.id == id));
        self
    }
}

impl Section {
    pub fn transform(&mut self, xf: &DAffine3) {
        let pl = self.placed(xf);
        (self.p, self.n) = (xf.transform_point3(self.p), pl.n);
    }
    /// The plane where the group is placed by `xf`.
    pub fn placed(&self, xf: &DAffine3) -> Plane {
        Plane::new(xf.transform_point3(self.p), (normal_matrix(xf) * self.n).normalize_or(self.n))
    }
}

/// A plane in the world as it is drawn.
pub struct Shown {
    pub item: Item,
    pub pl: Plane,
    pub corners: [DVec3; 4],
    pub symbol: String,
    pub cutting: bool,
    /// Hidden, but all that is hidden is being shown.
    pub ghost: bool,
}

/// How sections are shown.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SectionLook {
    /// Frames of the planes.
    pub planes: bool,
    /// Without this everything is shown whole.
    pub cuts: bool,
    pub fill: bool,
    pub color: [u8; 3],
    pub line: [u8; 3],
    pub width: f32,
}

impl Default for SectionLook {
    fn default() -> Self {
        Self { planes: true, cuts: true, fill: true, color: [84, 88, 96], line: [0, 0, 0], width: 3.0 }
    }
}

/// Whether a plane hides a point. What lies in the plane stays.
pub fn hides(pl: &Plane, p: DVec3) -> bool {
    pl.dist(p) > EPS
}

/// The part of a segment that no plane hides.
pub fn clip_seg(mut a: DVec3, mut b: DVec3, cuts: &[Plane]) -> Option<(DVec3, DVec3)> {
    for pl in cuts {
        match (hides(pl, a), hides(pl, b)) {
            (true, true) => return None,
            (true, false) => a = meets(pl, a, b),
            (false, true) => b = meets(pl, b, a),
            _ => {}
        }
    }
    Some((a, b))
}
/// How far from `a`, which is hidden, to `b`, which is not, the plane is.
pub fn share(pl: &Plane, a: DVec3, b: DVec3) -> f64 {
    let (s, t) = (pl.dist(a), pl.dist(b).min(0.0));
    (s / (s - t)).clamp(0.0, 1.0)
}
fn meets(pl: &Plane, a: DVec3, b: DVec3) -> DVec3 {
    a + (b - a) * share(pl, a, b)
}

/// Segments in which a plane cuts the faces of a model; closed lines if the model is closed.
pub fn slice(m: &Model, xf: &DAffine3, pl: &Plane) -> Vec<(DVec3, DVec3)> {
    let size = m.verts().last().map_or(0, |v| v.0 as usize + 1);
    let mut at: Vec<Option<(DVec3, bool)>> = vec![None; size];
    let mut sides = [false; 2];
    for (i, p) in m.verts() {
        let p = xf.transform_point3(p);
        let h = hides(pl, p);
        sides[h as usize] = true;
        at[i as usize] = Some((p, h));
    }
    let mut out = vec![];
    if sides != [true; 2] {
        return out;
    }
    let normals = normal_matrix(xf);
    let mut on = vec![];
    for (_, f) in m.faces() {
        on.clear();
        for l in &f.loops {
            for i in 0..l.len() {
                let (Some((a, h)), Some((b, k))) = (at[l[i] as usize], at[l[(i + 1) % l.len()] as usize]) else { continue };
                // Always from the hidden end, so that both faces beside an edge agree.
                match (h, k) {
                    (true, false) => on.push(meets(pl, a, b)),
                    (false, true) => on.push(meets(pl, b, a)),
                    _ => {}
                }
            }
        }
        let dir = pl.n.cross((normals * f.n).normalize_or_zero());
        on.sort_by(|a, b| a.dot(dir).total_cmp(&b.dot(dir)));
        out.extend(on.chunks_exact(2).map(|c| (c[0], c[1])).filter(|(a, b)| a.distance(*b) > EPS * 0.1));
    }
    out
}

/// Triangles covering what closed lines in a plane enclose. Lines inside others that do not
/// touch them bound holes, lines inside those something solid again, and so on; lines joined
/// to others are walls within the same thing. The triangles look along the plane's normal.
pub fn fill(segs: &[(DVec3, DVec3)], pl: &Plane) -> Vec<[DVec3; 3]> {
    let mut pts = Points::new(EPS);
    let mut seen = HashSet::new();
    let mut lines: Vec<(u32, u32)> = vec![];
    for &(a, b) in segs {
        let (a, b) = (pts.add(a), pts.add(b));
        if a != b && seen.insert((a.min(b), a.max(b))) {
            lines.push((a, b));
        }
    }
    let mut joined: Vec<u32> = (0..pts.at.len() as u32).collect();
    fn root(joined: &mut [u32], mut v: u32) -> u32 {
        while joined[v as usize] != v {
            joined[v as usize] = joined[joined[v as usize] as usize];
            v = joined[v as usize];
        }
        v
    }
    for (a, b) in &lines {
        let (a, b) = (root(&mut joined, *a), root(&mut joined, *b));
        joined[a as usize] = b;
    }
    let basis = pl.basis();
    let flat: Vec<DVec2> = pts.at.iter().map(|&p| basis.to2(p)).collect();
    struct Region {
        ids: Vec<u32>,
        flat: Vec<Vec<DVec2>>,
        whole: u32,
        lo: DVec2,
        hi: DVec2,
    }
    let regions: Vec<Region> = trace(&lines, |v| flat[v as usize])
        .into_iter()
        .map(|loops| {
            let at: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| flat[v as usize]).collect()).collect();
            let box_of = |f: fn(DVec2, DVec2) -> DVec2| at[0].iter().copied().reduce(f).unwrap_or_default();
            let (lo, hi) = (box_of(DVec2::min), box_of(DVec2::max));
            Region { whole: root(&mut joined, loops[0][0]), ids: loops.into_iter().flatten().collect(), flat: at, lo, hi }
        })
        .collect();
    let mut out = vec![];
    for r in &regions {
        // Judged at a corner, which the lines it does not touch keep clear of.
        let p = r.flat[0][0];
        let around = regions.iter().filter(|o| {
            o.whole != r.whole && p.cmpge(o.lo).all() && p.cmple(o.hi).all() && inside(p, [&o.flat[0][..]])
        });
        let around: HashSet<u32> = around.map(|o| o.whole).collect();
        if around.len() % 2 == 0 {
            out.extend(triangulate(&r.flat).into_iter().map(|t| t.map(|i| pts.at[r.ids[i] as usize])));
        }
    }
    out
}

/// A rectangle in the plane around what is given by its bounds, a little larger.
pub fn frame(pl: &Plane, corners: &[DVec3]) -> [DVec3; 4] {
    let b = pl.basis();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for c in corners {
        let q = b.to2(*c);
        (lo, hi) = (lo.min(q), hi.max(q));
    }
    if !lo.is_finite() {
        (lo, hi) = (DVec2::splat(-1.0), DVec2::splat(1.0));
    }
    let gap = ((hi - lo).max_element() * 0.06).max(0.01);
    let (lo, hi) = (lo - gap, hi + gap);
    [(lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y)].map(|(x, y)| b.o + b.u * x + b.v * y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    fn ring(m: &mut Model, lo: DVec2, hi: DVec2, z: f64) {
        let p = [(lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y)].map(|(x, y)| dvec3(x, y, z));
        m.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
    }
    /// A 4 × 4 × 2 block with a pocket 2 × 2, 1 deep, in its top.
    fn pocket() -> Model {
        let mut m = Model::default();
        ring(&mut m, DVec2::ZERO, DVec2::splat(4.), 0.);
        let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        m.push_pull(f, 2. * n).unwrap();
        ring(&mut m, DVec2::splat(1.), DVec2::splat(3.), 2.);
        let f = m.faces().find(|(_, f)| f.n.z > 0.5 && (m.area(f) - 4.).abs() < 1e-9).unwrap().0;
        m.push_pull(f, -1.).unwrap();
        m
    }
    fn area(t: &[[DVec3; 3]], n: DVec3) -> f64 {
        t.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).dot(n) * 0.5).sum()
    }

    #[test]
    fn slices_close_and_fill_with_holes() {
        let m = pocket();
        let turn = DAffine3::from_axis_angle(dvec3(1., 2., 3.).normalize(), 0.7) * DAffine3::from_translation(dvec3(5., 1., 2.));
        for xf in [DAffine3::IDENTITY, turn, turn * DAffine3::from_scale(dvec3(-1., 1., 1.))] {
            for (p, n, want) in [
                // Through the pocket, below it, upright beside it and across it.
                (dvec3(0., 0., 1.5), DVec3::Z, 12.),
                (dvec3(0., 0., 0.5), DVec3::Z, 16.),
                (dvec3(0.5, 0., 0.), DVec3::X, 8.),
                (dvec3(2., 0., 0.), -DVec3::X, 6.),
                // At the pocket's floor, which stays: the ring around it is cut, the floor is not filled.
                (dvec3(0., 0., 1.), DVec3::Z, 12.),
                // On the top and bottom nothing is cut off, or everything is.
                (dvec3(0., 0., 2.), DVec3::Z, 0.),
                (dvec3(0., 0., 0.), -DVec3::Z, 0.),
            ] {
                let s = Section { id: 1, name: String::new(), symbol: String::new(), p, n, hidden: 0, tag: 0 };
                let pl = s.placed(&xf);
                let t = fill(&slice(&m, &xf, &pl), &pl);
                assert!((area(&t, pl.n) - want).abs() < 1e-6, "{p} {n}: {}", area(&t, pl.n));
                assert!(t.iter().flatten().all(|q| pl.contains(*q)));
            }
        }
        // A wall inside is part of the same thing; a pipe within a pipe is two.
        let sq = |r: f64| {
            let p = [(-r, -r), (r, -r), (r, r), (-r, r)].map(|(x, y)| dvec3(x, y, 0.));
            (0..4).map(move |i| (p[i], p[(i + 1) % 4]))
        };
        let pl = Plane::new(DVec3::ZERO, DVec3::Z);
        let t = fill(&sq(1.).chain([(dvec3(-1., -1., 0.), dvec3(1., 1., 0.))]).collect::<Vec<_>>(), &pl);
        assert!((area(&t, DVec3::Z) - 4.).abs() < 1e-9);
        let t = fill(&sq(4.).chain(sq(3.)).chain(sq(2.)).chain(sq(1.)).collect::<Vec<_>>(), &pl);
        assert!((area(&t, DVec3::Z) - (64. - 36. + 16. - 4.)).abs() < 1e-9);
        // An open box gives lines but nothing to fill.
        let mut m = pocket();
        let top = m.faces().find(|(_, f)| f.n.z < -0.5).unwrap().0;
        m.erase_faces([top]);
        let pl = Plane::new(dvec3(0.5, 0., 0.), DVec3::X);
        let s = slice(&m, &DAffine3::IDENTITY, &pl);
        assert_eq!(s.len(), 3);
        assert!(fill(&s, &pl).is_empty());
    }

    #[test]
    fn segments_are_clipped_by_every_plane() {
        let cuts = [Plane::new(DVec3::X, DVec3::X), Plane::new(DVec3::ZERO, -DVec3::X)];
        let (a, b) = clip_seg(dvec3(-3., 1., 0.), dvec3(5., 1., 0.), &cuts).unwrap();
        assert!(a.distance(dvec3(0., 1., 0.)) < 1e-9 && b.distance(dvec3(1., 1., 0.)) < 1e-9);
        assert!(clip_seg(dvec3(2., 0., 0.), dvec3(5., 1., 0.), &cuts).is_none());
        // Lying in the plane.
        assert!(clip_seg(DVec3::X, dvec3(1., 5., 0.), &cuts).is_some());
    }

    #[test]
    fn damaged_planes_are_dropped() {
        let s = |id, n| Section { id, name: String::new(), symbol: String::new(), p: DVec3::ZERO, n, hidden: 0, tag: 0 };
        let all = Sections { list: vec![s(1, DVec3::ZERO), s(2, DVec3::Z)], active: Some(1) };
        let c = all.clone().checked();
        assert_eq!((c.list.len(), c.active), (1, Some(0)));
        assert_eq!(Sections { active: Some(0), ..all.clone() }.checked().active, None);
        assert_eq!(Sections { active: Some(9), ..all }.checked().active, None);
    }
}
