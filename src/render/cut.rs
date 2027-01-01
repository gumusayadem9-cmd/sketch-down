//! Cutting a scene off at section planes, and showing the planes themselves.

use super::{Item, LINE_WORDS, LineLook, Scene, TRI_WORDS, line, push3, rgba};
use crate::geom::Plane;
use crate::model::Model;
use crate::section::{Shown, clip_seg, fill, hides, share, slice};
use glam::{DAffine3, DVec3};
use std::array::from_fn;

pub const ACTIVE: [u8; 4] = [255, 135, 0, 255];
pub const IDLE: [u8; 4] = [112, 105, 97, 255];

/// How long the streams of a scene are.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Ends {
    pub tris: usize,
    pub clear: usize,
    pub lines: usize,
    pub pick: usize,
    pub verts: usize,
    pub edges: usize,
    own_verts: usize,
    own_edges: usize,
}

impl Ends {
    fn with(&self, o: &Self, f: impl Fn(usize, usize) -> usize) -> Self {
        Self {
            tris: f(self.tris, o.tris),
            clear: f(self.clear, o.clear),
            lines: f(self.lines, o.lines),
            pick: f(self.pick, o.pick),
            verts: f(self.verts, o.verts),
            edges: f(self.edges, o.edges),
            own_verts: f(self.own_verts, o.own_verts),
            own_edges: f(self.own_edges, o.own_edges),
        }
    }
    /// Counted from `from` on, and with `from` put before it.
    pub fn after(&self, from: &Self) -> Self {
        self.with(from, |a, b| a - b)
    }
    pub fn before(&self, from: &Self) -> Self {
        self.with(from, |a, b| a + b)
    }
}

/// What a plane leaves of a flat convex shape.
fn cut_shape<V: Copy>(shape: &[V], pl: &Plane, at: impl Fn(&V) -> DVec3, mix: impl Fn(&V, &V, f64) -> V) -> Vec<V> {
    let mut out = vec![];
    for (i, a) in shape.iter().enumerate() {
        let b = &shape[(i + 1) % shape.len()];
        let (h, k) = (hides(pl, at(a)), hides(pl, at(b)));
        if !h {
            out.push(*a);
        }
        // Always from the hidden end, so that triangles side by side stay so.
        if h && !k {
            out.push(mix(a, b, share(pl, at(a), at(b))));
        } else if k && !h {
            out.push(mix(b, a, share(pl, at(b), at(a))));
        }
    }
    out
}
fn cut_triangle<V: Copy>(t: [V; 3], cuts: &[Plane], at: impl Fn(&V) -> DVec3, mix: impl Fn(&V, &V, f64) -> V) -> Vec<[V; 3]> {
    let mut shape = t.to_vec();
    for pl in cuts {
        shape = cut_shape(&shape, pl, &at, &mix);
    }
    (2..shape.len()).map(|i| [shape[0], shape[i - 1], shape[i]]).collect()
}
fn point(words: &[u32]) -> DVec3 {
    DVec3::from_array(from_fn(|i| f32::from_bits(words[i]) as f64))
}

impl Scene {
    pub(super) fn ends(&self) -> Ends {
        Ends {
            tris: self.tris.len(),
            clear: self.clear.len(),
            lines: self.lines.len(),
            pick: self.pick.len(),
            verts: self.verts.len(),
            edges: self.edges.len(),
            own_verts: self.own_verts.len(),
            own_edges: self.own_edges.len(),
        }
    }

    /// Takes away what came later.
    pub(super) fn shorten(&mut self, to: &Ends) {
        self.tris.truncate(to.tris);
        self.clear.truncate(to.clear);
        self.lines.truncate(to.lines);
        self.pick.truncate(to.pick);
        self.verts.truncate(to.verts);
        self.edges.truncate(to.edges);
        self.curves.truncate(to.edges);
        self.own_verts.truncate(to.own_verts);
        self.own_edges.truncate(to.own_edges);
    }

    /// Takes away what planes hide of everything added since `from`.
    pub(super) fn cut_since(&mut self, from: &Ends, cuts: &[Plane]) {
        // Numbers that change along a face, and its colour and flags, which do not.
        type Vertex = ([f32; 8], [u32; 2]);
        let at = |v: &Vertex| DVec3::new(v.0[0] as f64, v.0[1] as f64, v.0[2] as f64);
        // What a plane has nothing to do with needs no cutting: true for what stays, false for what goes.
        let clear = |p: &[DVec3], cuts: &[Plane]| {
            let mut whole = true;
            for pl in cuts {
                let n = p.iter().filter(|p| hides(pl, **p)).count();
                if n == p.len() {
                    return Some(false);
                }
                whole &= n == 0;
            }
            whole.then_some(true)
        };
        let mix = |a: &Vertex, b: &Vertex, t: f64| (from_fn(|i| a.0[i] + (b.0[i] - a.0[i]) * t as f32), a.1);
        // Drawn coordinates are rounded; what lies in a plane must stay all the same.
        let far = self.bounds.map_or(0.0, |(lo, hi)| lo.abs().max(hi.abs()).max_element());
        let loose: Vec<Plane> = cuts.iter().map(|pl| Plane { d: pl.d + far * 3e-7, ..*pl }).collect();
        for (tris, from) in [(&mut self.tris, from.tris), (&mut self.clear, from.clear)] {
            let all = tris.split_off(from);
            tris.reserve(all.len());
            for t in all.chunks_exact(3 * TRI_WORDS) {
                if let Some(stays) = clear(&[0, 1, 2].map(|k| point(&t[k * TRI_WORDS..])), &loose) {
                    if stays {
                        tris.extend_from_slice(t);
                    }
                    continue;
                }
                let v: [Vertex; 3] = from_fn(|k| {
                    let w = &t[k * TRI_WORDS..];
                    (from_fn(|i| f32::from_bits(w[if i < 6 { i } else { i + 2 }])), [w[6], w[7]])
                });
                for (n, [colour, flags]) in cut_triangle(v, &loose, at, mix).iter().flatten() {
                    let n = n.map(f32::to_bits);
                    tris.extend(&n[..6]);
                    tris.extend([*colour, *flags, n[6], n[7]]);
                }
            }
        }
        for (i, t) in self.pick.split_off(from.pick) {
            // A sliver has no direction of its own.
            let wide = |t: &[DVec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length_squared() > 1e-20;
            if let Some(stays) = clear(&t, cuts) {
                if stays && wide(&t) {
                    self.pick.push((i, t));
                }
                continue;
            }
            let parts = cut_triangle(t, cuts, |p| *p, |a, b, t| *a + (*b - *a) * t);
            self.pick.extend(parts.into_iter().filter(wide).map(|t| (i, t)));
        }
        let all = self.lines.split_off(from.lines);
        self.lines.reserve(all.len());
        for l in all.chunks_exact(LINE_WORDS) {
            if let Some((p, q)) = clip_seg(point(l), point(&l[3..]), &loose) {
                push3(&mut self.lines, p.as_vec3());
                push3(&mut self.lines, q.as_vec3());
                self.lines.extend_from_slice(&l[6..]);
            }
        }
        let curves = self.curves.split_off(from.edges);
        for ((i, a, b, c), curve) in self.edges.split_off(from.edges).into_iter().zip(curves) {
            if let Some((a, b)) = clip_seg(a, b, cuts) {
                self.edges.push((i, a, b, c));
                self.curves.push(curve);
            }
        }
        let own = self.own_edges.split_off(from.own_edges);
        self.own_edges.extend(own.into_iter().filter_map(|(i, a, b)| clip_seg(a, b, cuts).map(|(a, b)| (i, a, b))));
        let shown = |p: DVec3| !cuts.iter().any(|pl| hides(pl, p));
        let verts = self.verts.split_off(from.verts);
        self.verts.extend(verts.into_iter().filter(|v| shown(v.1)));
        let own = self.own_verts.split_off(from.own_verts);
        self.own_verts.extend(own.into_iter().filter(|v| shown(v.1)));
    }

    /// Draws where the planes cut a model: thick lines, and the inside of what is closed. Both
    /// can be snapped to, and the inside covers what is behind it. They stand for the group
    /// they belong to; of the active model they are no part that could be picked.
    pub(super) fn show_cuts(&mut self, m: &Model, xf: &DAffine3, cuts: &[Plane], owner: Option<Item>) {
        let (look, faded) = (self.sections, owner == Some(Item::Outside));
        let owner = owner.unwrap_or(Item::Outside);
        let solid = |[r, g, b]: [u8; 3]| [r, g, b, 255];
        for (i, pl) in cuts.iter().enumerate() {
            let others: Vec<Plane> = cuts.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, p)| *p).collect();
            let segs = slice(m, xf, pl);
            for (a, b) in segs.iter().filter_map(|s| clip_seg(s.0, s.1, &others)) {
                line(&mut self.lines, a, b, LineLook { faded, ..LineLook::fixed(solid(look.line), look.width) });
                self.edges.push((owner, a, b, false));
                self.curves.push(0);
            }
            if !look.fill {
                continue;
            }
            let flags = (16 | (faded as u32) << 2) as f32;
            for t in fill(&segs, pl) {
                for t in cut_triangle(t, &others, |p| *p, |a, b, t| *a + (*b - *a) * t) {
                    self.pick.push((owner, t));
                    for p in t {
                        push3(&mut self.tris, p.as_vec3());
                        push3(&mut self.tris, pl.n.as_vec3());
                        self.tris.extend([rgba(solid(look.color)), flags.to_bits(), 0, 0]);
                    }
                }
            }
        }
    }

    /// Draws the frame of a section plane, with arrows at its corners pointing at what stays.
    pub fn show_plane(&mut self, s: Shown, selected: bool) {
        let color = if selected {
            super::SELECTED
        } else if s.cutting {
            ACTIVE
        } else {
            IDLE
        };
        let own = matches!(s.item, Item::Section(_));
        let look = LineLook { dotted: s.ghost, faded: !own, ..LineLook::fixed(color, if own { 2.2 } else { 1.4 }) };
        let c = s.corners;
        let size = c[0].distance(c[2]) * 0.04;
        for i in 0..4 {
            line(&mut self.lines, c[i], c[(i + 1) % 4], look);
            let (tip, along) = (c[i] - s.pl.n * size, (c[(i + 1) % 4] - c[i]).normalize_or_zero() * size * 0.3);
            line(&mut self.lines, c[i], tip, look);
            for side in [along, -along] {
                line(&mut self.lines, tip, tip + s.pl.n * size * 0.4 + side, look);
            }
        }
        self.planes.push(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Look;
    use crate::material::{Materials, Paint, stock};
    use crate::section::SectionLook;
    use glam::dvec3;
    use std::collections::HashSet;

    fn cube() -> Model {
        let mut m = Model::default();
        let p = [DVec3::ZERO, DVec3::X * 2., dvec3(2., 2., 0.), DVec3::Y * 2.];
        m.draw(&(0..4).map(|i| (p[i], p[(i + 1) % 4])).collect::<Vec<_>>(), false);
        let (f, n) = m.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        m.push_pull(f, 2. * n).unwrap();
        m
    }
    fn scene(cuts: Vec<Plane>, sections: SectionLook, owner: Option<Item>) -> Scene {
        let mut s = Scene { sections, outlines: true, look: Look { cuts, ..Look::default() }, ..Scene::new(1) };
        s.add(&cube(), &DAffine3::IDENTITY, owner, &HashSet::new());
        s
    }
    /// Area of the visible triangles with these flags, as seen along their normals.
    fn area(s: &Scene, flags: f32) -> f64 {
        let t = s.tris.chunks(3 * TRI_WORDS).filter(|t| f32::from_bits(t[7]) == flags);
        t.map(|t| (point(&t[TRI_WORDS..]) - point(t)).cross(point(&t[2 * TRI_WORDS..]) - point(t)).dot(point(&t[3..])) * 0.5).sum()
    }

    #[test]
    fn everything_ends_at_the_plane() {
        let pl = Plane::new(dvec3(0., 0., 0.5), DVec3::Z);
        let on = |p: DVec3| p.z < 0.5 + 1e-6;
        for owner in [None, Some(Item::Inst(0))] {
            let s = scene(vec![pl], SectionLook::default(), owner);
            assert!((area(&s, 0.) - (4. + 4.)).abs() < 1e-5, "{}", area(&s, 0.));
            // The fill faces what was cut off.
            assert!((area(&s, 16.) - 4.).abs() < 1e-5);
            assert!(s.tris.chunks(TRI_WORDS).all(|v| on(point(v))));
            assert!(s.pick.iter().all(|(_, t)| t.iter().all(|p| on(*p))));
            let picked: f64 = s.pick.iter().map(|(_, t)| (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5).sum();
            assert!((picked - 12.).abs() < 1e-9, "the fill covers what is behind");
            assert!(s.lines.chunks(LINE_WORDS).all(|l| on(point(l)) && on(point(&l[3..]))));
            let thick = s.lines.chunks(LINE_WORDS).filter(|l| f32::from_bits(l[7]) == 3.0).count();
            assert_eq!(thick, 4);
            assert_eq!(s.own_edges.len() + s.edges.len(), 8 + 4);
            assert_eq!(s.own_verts.len() + s.verts.len(), 4);
            assert_eq!(s.edges.len(), s.curves.len());
            // The view is still fitted to the whole.
            assert_eq!(s.bounds.unwrap().1.z, 2.0);
        }
        let s = scene(vec![pl], SectionLook { fill: false, ..SectionLook::default() }, None);
        assert_eq!(area(&s, 16.), 0.);
        let s = scene(vec![pl], SectionLook { cuts: false, ..SectionLook::default() }, None);
        assert!((area(&s, 0.) - 24.).abs() < 1e-5);
        assert_eq!(s.own_edges.len(), 12);
    }

    #[test]
    fn planes_cut_each_other() {
        let cuts = vec![Plane::new(dvec3(0., 0., 0.5), DVec3::Z), Plane::new(dvec3(0.5, 0., 0.), DVec3::X)];
        let s = scene(cuts, SectionLook::default(), None);
        // A beam 0.5 × 0.5 × 2: two fills of 0.5 × 2 and four outer faces.
        assert!((area(&s, 16.) - 2.).abs() < 1e-5, "{}", area(&s, 16.));
        assert!((area(&s, 0.) - (2. * 0.25 + 2.)).abs() < 1e-5);
        // All of it away.
        let s = scene(vec![Plane::new(-DVec3::Z, DVec3::Z)], SectionLook::default(), None);
        assert!(s.tris.is_empty() && s.lines.is_empty() && s.pick.is_empty() && s.own_verts.is_empty());
        // Nothing away: the plane lies in the top.
        let s = scene(vec![Plane::new(DVec3::Z * 2., DVec3::Z)], SectionLook::default(), None);
        assert_eq!((s.lines.len() / LINE_WORDS, s.pick.len()), (12, 12));
    }

    #[test]
    fn pictures_and_clear_faces_are_cut_too() {
        let mut all = Materials::default();
        stock::all().iter().for_each(|m| all.add(m.clone()));
        let clear = Paint::of(stock::all().iter().find(|m| m.see_through()).unwrap().id);
        let pl = Plane::new(dvec3(0.3, 0., 0.5), dvec3(1., 0., 2.).normalize());
        for paint in [Paint::of(1), clear] {
            let look = |cuts| Look { cuts, color: Some(paint), ..Look::default() };
            let drawn = |cuts| {
                let mut s = Scene { materials: all.clone().into(), look: look(cuts), ..Scene::new(1) };
                s.add(&cube(), &DAffine3::IDENTITY, None, &HashSet::new());
                s
            };
            let (whole, cut) = (drawn(vec![]), drawn(vec![pl]));
            let of = |s: &Scene| if paint == clear { s.clear.clone() } else { s.tris.clone() };
            let own = |v: &&[u32]| f32::from_bits(v[7]) as u32 & 16 == 0;
            let (whole, left) = (of(&whole), of(&cut).chunks(TRI_WORDS).filter(own).collect::<Vec<_>>().concat());
            assert!(!left.is_empty() && left.chunks(TRI_WORDS).all(|v| point(v).dot(pl.n) < pl.d + 1e-5));
            assert_eq!(cut.clear.is_empty(), paint != clear);
            for v in left.chunks(TRI_WORDS) {
                let n = point(&v[3..]);
                // The picture at this point, worked out from the triangle of the whole face.
                let t = whole.chunks(3 * TRI_WORDS).find(|t| point(&t[3..]).dot(n) > 0.99).unwrap();
                let [a, b, c] = from_fn(|k| &t[k * TRI_WORDS..]);
                let (p, x, y) = (point(v) - point(a), point(b) - point(a), point(c) - point(a));
                let area = x.cross(y).dot(n);
                let (i, j) = (p.cross(y).dot(n) / area, x.cross(p).dot(n) / area);
                for w in [8, 9] {
                    let [a, b, c, d] = [a, b, c, v].map(|t| f32::from_bits(t[w]) as f64);
                    assert!((a + (b - a) * i + (c - a) * j - d).abs() < 1e-4);
                }
                assert_eq!(v[6..8], t[6..8]);
            }
        }
    }
}
