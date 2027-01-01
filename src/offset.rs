//! Parallel outlines in the plane, with mitred corners.
//!
//! Moving an outline sweeps a band along it. The band is a sum of counter-clockwise
//! pieces, one per edge and one per opening corner, so its winding number is nowhere
//! negative. What remains of a region is therefore exactly where the winding number of
//! the region minus the band is positive, however often the moved outline crosses
//! itself: inverted loops vanish and narrow parts fall apart by themselves.

use crate::geom::{EPS, area2, inside, interior_point};
use crate::model::trace;
use glam::DVec2;
use std::collections::{HashMap, HashSet};

/// Points closer than this are one point. Well below `EPS`, so that the model's own
/// welding never sees two of them.
const NEAR: f64 = 1e-6;
/// Longest mitre, as a multiple of the distance; sharper corners are cut off square.
const MITRE: f64 = 20.0;

/// What a side of the result is parallel to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origin {
    /// This edge, counting through all outlines given.
    Edge(usize),
    /// The square end of a very sharp corner.
    Corner,
    /// Not new: part of an outline that was to stay where it is.
    Fixed,
    /// End of a band.
    Cut,
}

/// A polygon or polyline. Side `i` runs from point `i` to the next.
#[derive(Clone, Debug)]
pub struct Path {
    pub pts: Vec<DVec2>,
    pub of: Vec<Origin>,
}

impl Path {
    pub fn sides(&self) -> impl Iterator<Item = (DVec2, DVec2, Origin)> + '_ {
        self.of.iter().enumerate().map(|(i, &o)| (self.pts[i], self.pts[(i + 1) % self.pts.len()], o))
    }
}

struct Seg {
    a: DVec2,
    b: DVec2,
    of: Origin,
}

/// Shrinks a region bounded by `loops` (outer one counter-clockwise, holes clockwise),
/// moving loop `i` inwards by `by[i]`; negative values move it outwards. Returns the
/// boundary of what is left, oriented the same way.
pub fn region(loops: &[Vec<DVec2>], by: &[f64]) -> Vec<Path> {
    let Some((outer, &d)) = loops.first().zip(by.first()) else { return vec![] };
    let (lo, hi) = outer.iter().fold((outer[0], outer[0]), |(l, h), &p| (l.min(p), h.max(p)));
    // Something left would have to hold a circle of this radius.
    if 2.0 * d >= (hi - lo).min_element() {
        return vec![];
    }
    if let [l] = loops {
        let turns = |i: usize| (l[(i + 1) % l.len()] - l[i]).perp_dot(l[(i + 2) % l.len()] - l[(i + 1) % l.len()]);
        let shape = moved(l, true, d, 0);
        let whole = shape.iter().all(|s| s.of != Origin::Cut);
        if whole && (0..l.len()).all(|i| turns(i) >= 0.0) {
            return vec![Path { pts: shape.iter().map(|s| s.a).collect(), of: shape.iter().map(|s| s.of).collect() }];
        }
    }
    let mut segs = vec![];
    let mut first = 0;
    for (l, &d) in loops.iter().zip(by) {
        segs.extend(moved(l, true, d, first));
        first += l.len();
    }
    let map = Arrangement::new(&segs);
    let edge = map.boundary();
    let sides: Vec<(u32, u32)> = edge.iter().copied().collect();
    let mut out = vec![];
    for loops in trace(&sides, |v| map.pts[v as usize]) {
        let l2: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| map.pts[v as usize]).collect()).collect();
        let length: f64 = (0..l2[0].len()).map(|i| l2[0][i].distance(l2[0][(i + 1) % l2[0].len()])).sum();
        if area2(&l2[0]) > EPS * length && interior_point(&l2).is_some_and(|p| winding(p, &segs) > 0) {
            out.extend(loops.into_iter().map(|l| map.path(l, true)).filter(|p| p.pts.len() > 2));
        }
    }
    out
}

/// Moves an open polyline to its left by `d` (to its right when negative).
pub fn chain(pts: &[DVec2], d: f64) -> Vec<Path> {
    if d < 0.0 {
        let back: Vec<DVec2> = pts.iter().rev().copied().collect();
        let last = pts.len() - 2;
        let mut out = chain(&back, -d);
        for p in &mut out {
            // Run the way the original does.
            p.pts.reverse();
            p.of.reverse();
            p.of.iter_mut().for_each(|o| *o = if let Origin::Edge(i) = *o { Origin::Edge(last - i) } else { *o });
        }
        out.reverse();
        return out;
    }
    let far = moved(pts, false, d, 0);
    let (Some(a), Some(b)) = (far.first().map(|s| s.a), far.last().map(|s| s.b)) else { return vec![] };
    // The band covers both sides, or a part of the chain folded back closely would let the
    // line through to its other side.
    let other = moved(pts, false, -d, 0);
    let (Some(c), Some(e)) = (other.first().map(|s| s.a), other.last().map(|s| s.b)) else { return vec![] };
    let mut segs: Vec<Seg> = other.into_iter().map(|s| Seg { of: Origin::Cut, ..s }).collect();
    segs.push(Seg { a: e, b, of: Origin::Cut });
    segs.extend(far.into_iter().map(|s| Seg { a: s.b, b: s.a, of: s.of }));
    segs.push(Seg { a, b: c, of: Origin::Cut });
    let map = Arrangement::new(&segs);
    // The band lies to the left of its boundary, so its far side runs backwards.
    let sides = map.boundary().into_iter().filter(|s| matches!(map.of(*s), Origin::Edge(_) | Origin::Corner));
    let mut next: HashMap<u32, u32> = sides.map(|(a, b)| (b, a)).collect();
    let ends: HashSet<u32> = next.values().copied().collect();
    let mut starts: Vec<u32> = next.keys().copied().filter(|v| !ends.contains(v)).collect();
    // In the order of the original.
    starts.sort_by_key(|v| if let Origin::Edge(i) = map.of((next[v], *v)) { i } else { usize::MAX });
    let mut out = vec![];
    for s in starts {
        let mut l = vec![s];
        while let Some(v) = next.remove(&l[l.len() - 1]) {
            l.push(v);
        }
        out.push(map.path(l, false));
    }
    out
}

/// The outline with every edge moved to its left by `d`, not yet cleaned up.
fn moved(l: &[DVec2], closed: bool, d: f64, first: usize) -> Vec<Seg> {
    let count = if closed { l.len() } else { l.len() - 1 };
    let at = |i: usize| l[i % l.len()];
    if d == 0.0 {
        return (0..count).map(|i| Seg { a: at(i), b: at(i + 1), of: Origin::Fixed }).collect();
    }
    let dir: Vec<DVec2> = (0..count).map(|i| (at(i + 1) - at(i)).normalize_or_zero()).collect();
    let before = |i: usize| (i + count - 1) % count;
    /// Corner `i` lies between edge `i - 1` and edge `i`.
    #[derive(Clone, Copy)]
    struct Corner {
        cos: f64,
        /// The moved edges meet before their ends.
        closing: bool,
    }
    let corners: Vec<Corner> = (0..count)
        .map(|i| {
            let (u, v) = (dir[before(i)], dir[i]);
            Corner { cos: u.dot(v), closing: u.perp_dot(v) * d > 0.0 }
        })
        .collect();
    // How much a closing corner takes from both its edges.
    let bite = |i: usize| {
        let c = corners[i % count];
        let inner = closed || (i > 0 && i < count);
        if inner && c.closing { d.abs() * ((1.0 - c.cos) / (1.0 + c.cos).max(1e-12)).sqrt() } else { 0.0 }
    };
    let lasts: Vec<bool> = (0..count).map(|i| at(i).distance(at(i + 1)) - bite(i) - bite(i + 1) > NEAR).collect();
    let mut pts: Vec<(DVec2, Origin)> = vec![]; // each with the side that follows it
    for i in 0..count {
        let edge = Origin::Edge(first + i);
        let (v, n) = (at(i), dir[i].perp() * d);
        if !closed && i == 0 {
            pts.push((v + n, edge));
            continue;
        }
        let (u, m) = (dir[before(i)], dir[before(i)].perp() * d);
        let c = corners[i];
        let mitre = v + (m + n) / (1.0 + c.cos);
        if c.closing {
            if lasts[i] && lasts[before(i)] {
                pts.push((mitre, edge));
            } else {
                pts.extend([(v + m, Origin::Cut), (v, Origin::Cut), (v + n, edge)]);
            }
        } else if 2.0 / (1.0 + c.cos).max(1e-12) <= MITRE * MITRE {
            pts.push((mitre, edge));
        } else {
            pts.extend([(v + m + u * d.abs(), Origin::Corner), (v + n - dir[i] * d.abs(), edge)]);
        }
    }
    if !closed {
        pts.push((at(count) + dir[count - 1].perp() * d, Origin::Cut));
        return pts.windows(2).map(|w| Seg { a: w[0].0, b: w[1].0, of: w[0].1 }).collect();
    }
    (0..pts.len()).map(|i| Seg { a: pts[i].0, b: pts[(i + 1) % pts.len()].0, of: pts[i].1 }).collect()
}

fn winding(p: DVec2, segs: &[Seg]) -> i32 {
    let mut w = 0;
    for s in segs {
        let up = s.b.y > p.y;
        if (s.a.y > p.y) != up {
            let right = s.a.x + (s.b.x - s.a.x) * (p.y - s.a.y) / (s.b.y - s.a.y) > p.x;
            w += if !right { 0 } else if up { 1 } else { -1 };
        }
    }
    w
}

/// Segments cut wherever they meet.
struct Arrangement<'a> {
    segs: &'a [Seg],
    pts: Vec<DVec2>,
    parts: HashMap<(u32, u32), Origin>,
}

fn key((a, b): (u32, u32)) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl<'a> Arrangement<'a> {
    fn new(segs: &'a [Seg]) -> Self {
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        let mut pts: Vec<DVec2> = vec![];
        let mut add = |p: DVec2| {
            let c = (p / NEAR).floor().as_i64vec2();
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (c.x.saturating_add(x), c.y.saturating_add(y))));
            let known = around.filter_map(|k| grid.get(&k)).flatten().any(|&i| pts[i as usize].distance(p) < NEAR);
            if !known {
                grid.entry((c.x, c.y)).or_default().push(pts.len() as u32);
                pts.push(p);
            }
        };
        segs.iter().for_each(|s| add(s.a));
        segs.iter().for_each(|s| add(s.b));
        for (i, s) in segs.iter().enumerate() {
            let (lo, hi) = (s.a.min(s.b), s.a.max(s.b));
            for r in &segs[i + 1..] {
                if r.a.max(r.b).cmplt(lo).any() || r.a.min(r.b).cmpgt(hi).any() {
                    continue;
                }
                let (u, v, w) = (s.b - s.a, r.b - r.a, r.a - s.a);
                let k = u.perp_dot(v);
                if k.abs() > 1e-12 * u.length() * v.length() {
                    let (t, q) = (w.perp_dot(v) / k, w.perp_dot(u) / k);
                    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&q) {
                        add(s.a + u * t);
                    }
                }
            }
        }
        // Cutting at every point nearby, whichever segment it came from, keeps the pieces consistent.
        let mut parts = HashMap::new();
        for s in segs {
            let (d, len) = (s.b - s.a, s.a.distance(s.b));
            let (lo, hi) = (s.a.min(s.b) - NEAR, s.a.max(s.b) + NEAR);
            let mut on: Vec<(f64, u32)> = vec![];
            for (i, p) in pts.iter().enumerate() {
                if p.cmplt(lo).any() || p.cmpgt(hi).any() {
                    continue;
                }
                let t = if len > NEAR { (*p - s.a).dot(d) / len } else { 0.0 };
                if (s.a + d * (t / len.max(NEAR)).clamp(0.0, 1.0)).distance(*p) < NEAR {
                    on.push((t, i as u32));
                }
            }
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            for w in on.windows(2) {
                let of = parts.entry(key((w[0].1, w[1].1))).or_insert(s.of);
                if matches!(s.of, Origin::Edge(_)) {
                    *of = s.of;
                }
            }
        }
        Self { segs, pts, parts }
    }
    fn of(&self, side: (u32, u32)) -> Origin {
        self.parts[&key(side)]
    }
    /// Sides, directed, that have a positive winding number on their left only.
    fn boundary(&self) -> HashSet<(u32, u32)> {
        let all: Vec<(u32, u32)> = self.parts.keys().copied().collect();
        let mut out = HashSet::new();
        for loops in trace(&all, |v| self.pts[v as usize]) {
            let l2: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| self.pts[v as usize]).collect()).collect();
            if !interior_point(&l2).is_some_and(|p| winding(p, self.segs) > 0) {
                continue;
            }
            for l in loops {
                for i in 0..l.len() {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if !out.remove(&(b, a)) {
                        out.insert((a, b));
                    }
                }
            }
        }
        out
    }
    /// Joins the pieces of one moved edge again.
    fn path(&self, mut l: Vec<u32>, closed: bool) -> Path {
        let n = l.len();
        let sides = if closed { n } else { n - 1 };
        let of: Vec<Origin> = (0..sides).map(|i| self.of((l[i], l[(i + 1) % n]))).collect();
        let joint = |i: usize| (closed || (i > 0 && i < sides)) && of[(i + sides - 1) % sides] == of[i % sides];
        let straight = |i: usize| {
            let [a, b, c] = [i + n - 1, i, i + 1].map(|k| self.pts[l[k % n] as usize]);
            (b - a).normalize().perp_dot((c - b).normalize()).abs() < 1e-4 && (b - a).dot(c - b) > 0.0
        };
        let keep: Vec<bool> = (0..n).map(|i| !(joint(i) && straight(i))).collect();
        let of = (0..sides).filter(|&i| keep[i]).map(|i| of[i]).collect();
        let mut k = keep.iter();
        l.retain(|_| *k.next().unwrap());
        Path { pts: l.into_iter().map(|v| self.pts[v as usize]).collect(), of }
    }
}

/// Distance to the nearest side, and whether the point lies within the outline.
pub fn distance(p: DVec2, l: &[DVec2], closed: bool) -> (f64, bool) {
    let sides = if closed { l.len() } else { l.len() - 1 };
    let near = |i: usize| {
        let (a, d) = (l[i], l[(i + 1) % l.len()] - l[i]);
        (a + d * ((p - a).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0)).distance(p)
    };
    ((0..sides).map(near).fold(f64::INFINITY, f64::min), closed && inside(p, [l]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec2;

    fn poly(p: &[(f64, f64)]) -> Vec<DVec2> {
        p.iter().map(|&(x, y)| dvec2(x, y)).collect()
    }
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
        poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
    }
    fn hole(mut l: Vec<DVec2>) -> Vec<DVec2> {
        l.reverse();
        l
    }
    fn ngon(n: usize, r: f64) -> Vec<DVec2> {
        (0..n).map(|i| DVec2::from_angle(i as f64 / n as f64 * std::f64::consts::TAU) * r).collect()
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }
    fn area(r: &[Path]) -> f64 {
        r.iter().map(|p| area2(&p.pts)).sum()
    }
    /// Number of outer loops and of holes.
    fn count(r: &[Path]) -> (usize, usize) {
        let outer = r.iter().filter(|p| area2(&p.pts) > 0.0).count();
        (outer, r.len() - outer)
    }
    fn uncrossed(r: &[Path]) {
        let sides: Vec<_> = r.iter().flat_map(Path::sides).collect();
        for (i, s) in sides.iter().enumerate() {
            assert!(s.0.distance(s.1) > NEAR);
            for t in &sides[i + 1..] {
                let (u, v, w) = (s.1 - s.0, t.1 - t.0, t.0 - s.0);
                let k = u.perp_dot(v);
                if k.abs() > 1e-9 {
                    let (a, b) = (w.perp_dot(v) / k, w.perp_dot(u) / k);
                    let (e, f) = (1e-5 / u.length(), 1e-5 / v.length());
                    assert!(!(a > e && a < 1.0 - e && b > f && b < 1.0 - f), "{s:?} crosses {t:?}");
                }
            }
        }
    }
    /// The checks that hold for any result: right area, nothing crossing.
    fn check(loops: &[Vec<DVec2>], d: f64, want: f64, counts: (usize, usize)) -> Vec<Path> {
        let r = region(loops, &vec![d; loops.len()]);
        uncrossed(&r);
        near(area(&r), want);
        assert_eq!(count(&r), counts);
        r
    }

    #[test]
    fn convex() {
        let sq = rect(0., 0., 2., 2.);
        check(&[sq.clone()], 0.5, 1.0, (1, 0));
        check(&[sq.clone()], -0.5, 9.0, (1, 0));
        check(&[sq.clone()], 0.0, 4.0, (1, 0));
        check(&[sq.clone()], 1.0, 0.0, (0, 0));
        check(&[sq], 5.0, 0.0, (0, 0));
        // An edge that dies on the way: a bevelled corner disappears.
        let cut = poly(&[(0., 0.), (4., 0.), (4., 3.9), (3.9, 4.), (0., 4.)]);
        let r = check(&[cut], 1.0, 4.0, (1, 0));
        assert_eq!(r[0].pts.len(), 4);
        assert_eq!(r[0].of.iter().filter(|o| matches!(o, Origin::Edge(2))).count(), 0);
    }

    #[test]
    fn collinear_points_stay_harmless() {
        let l = poly(&[(0., 0.), (1., 0.), (2., 0.), (2., 2.), (0., 2.)]);
        check(&[l.clone()], 0.5, 1.0, (1, 0));
        check(&[l], -0.5, 9.0, (1, 0));
    }

    #[test]
    fn reflex_corner() {
        let l = poly(&[(0., 0.), (2., 0.), (2., 1.), (1., 1.), (1., 2.), (0., 2.)]);
        let r = check(&[l.clone()], 0.25, 1.25, (1, 0));
        assert_eq!(r[0].pts.len(), 6);
        assert!(r[0].pts.iter().any(|p| p.distance(dvec2(0.75, 0.75)) < 1e-9), "mitred reflex corner");
        // Growing: area + perimeter·d + (5 − 1)·d².
        check(&[l.clone()], -0.5, 3.0 + 4.0 + 1.0, (1, 0));
        // The arms are one wide: they are gone at the same moment as the corner.
        check(&[l], 0.5, 0.0, (0, 0));
    }

    #[test]
    fn circle() {
        for n in [24, 96, 360] {
            let k = (std::f64::consts::PI / n as f64).cos();
            let full = area2(&ngon(n, 1.0));
            for d in [0.25, 0.9, -0.5] {
                let r = check(&[ngon(n, 1.0)], d, full * (1.0 - d / k) * (1.0 - d / k), (1, 0));
                assert_eq!(r[0].pts.len(), n);
                assert!(r[0].of.iter().enumerate().all(|(i, o)| *o == Origin::Edge(i)));
            }
            check(&[ngon(n, 1.0)], 1.0, 0.0, (0, 0));
        }
    }

    #[test]
    fn narrow_neck_falls_apart() {
        // Two 2 × 2 squares joined by a neck 1 wide and 1 long.
        let l = poly(&[
            (0., 0.), (2., 0.), (2., 0.5), (3., 0.5), (3., 0.), (5., 0.),
            (5., 2.), (3., 2.), (3., 1.5), (2., 1.5), (2., 2.), (0., 2.),
        ]);
        let whole = 9.0;
        // Still in one piece: 8 convex and 4 reflex corners, perimeter 18 − 0.
        let per = 2.0 * (2.0 + 0.5 + 1.0 + 0.5 + 2.0) + 4.0;
        check(&[l.clone()], 0.25, whole - per * 0.25 + 4.0 * 0.0625, (1, 0));
        check(&[l.clone()], 0.6, 2.0 * 0.8 * 0.8, (2, 0));
        check(&[l.clone()], 0.5, 2.0, (2, 0));
        check(&[l], 1.0, 0.0, (0, 0));
    }

    #[test]
    fn holes_grow_and_meet() {
        let o = rect(0., 0., 4., 4.);
        let h = hole(rect(1.5, 1.5, 2.5, 2.5));
        let both = [o.clone(), h.clone()];
        check(&both, 0.5, 9.0 - 4.0, (1, 1));
        check(&both, 0.75, 0.0, (0, 0));
        // One loop at a time; the other stays, and is not reported as new.
        let r = region(&both, &[0.5, 0.0]);
        near(area(&r), 8.0);
        assert!(r.iter().flat_map(Path::sides).all(|s| (s.2 == Origin::Fixed) == (s.0.x > 1. && s.0.x < 3. && s.0.y > 1. && s.0.y < 3.)));
        // A hole reaching the rim opens the ring.
        let off = [rect(0., 0., 6., 4.), hole(rect(2.5, 0.5, 3.5, 2.5))];
        let r = check(&off, 0.5, 5.0 * 3.0 - 2.0 * 2.5, (1, 0));
        assert_eq!(r[0].pts.len(), 8);
        // A hole that grows past both long sides cuts the region in two.
        let two = [rect(0., 0., 6., 2.), hole(rect(2.5, 0.8, 3.5, 1.2))];
        let r = region(&two, &[0.0, 0.9]);
        uncrossed(&r);
        near(area(&r), 2.0 * (2.5 - 0.9) * 2.0);
        assert_eq!(count(&r), (2, 0));
        // Two holes growing into one.
        let pair = [rect(0., 0., 6., 4.), hole(rect(1.5, 1.5, 2.5, 2.5)), hole(rect(3.5, 1.5, 4.5, 2.5))];
        let r = region(&pair, &[0.0, 0.6, 0.6]);
        near(area(&r), 24.0 - 4.2 * 2.2);
        assert_eq!(count(&r), (1, 1));
    }

    #[test]
    fn growing_closes_a_bay() {
        // A ring with a slit 0.5 wide.
        let c = poly(&[(0., 0.), (4., 0.), (4., 1.75), (3., 1.75), (3., 1.), (1., 1.), (1., 3.), (3., 3.), (3., 2.25), (4., 2.25), (4., 4.), (0., 4.)]);
        let r = region(&[c], &[-0.3]);
        uncrossed(&r);
        assert_eq!(count(&r), (1, 1));
        near(area(&r), 4.6 * 4.6 - 1.4 * 1.4);
    }

    #[test]
    fn sharp_corners_are_cut_off() {
        let thorn = poly(&[(0., 0.), (10., 0.), (0., 0.1)]);
        let r = region(&[thorn], &[-0.5]);
        uncrossed(&r);
        let tip = r[0].pts.iter().fold(0.0f64, |m, p| m.max(p.x));
        assert!((10.49..10.51).contains(&tip), "{tip}");
        assert!(r[0].of.contains(&Origin::Corner));
    }

    /// Small deterministic generator.
    fn rng(s: &mut u64) -> f64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        (*s >> 11) as f64 / (1u64 << 53) as f64
    }

    #[test]
    fn random_shapes_keep_their_distance() {
        let mut s = 0x1234_5678_9abc_def1;
        for round in 0..300 {
            let n = 4 + (rng(&mut s) * 12.0) as usize;
            let l: Vec<DVec2> = (0..n)
                .map(|i| {
                    let a = (i as f64 + rng(&mut s) * 0.8) / n as f64 * std::f64::consts::TAU;
                    DVec2::from_angle(a) * (0.3 + rng(&mut s) * 2.0)
                })
                .collect();
            if area2(&l) < 0.1 {
                continue;
            }
            let d = 0.02 + rng(&mut s) * 0.4;
            let (small, big) = (region(std::slice::from_ref(&l), &[d]), region(std::slice::from_ref(&l), &[-d]));
            uncrossed(&small);
            uncrossed(&big);
            assert!(area(&small) < area2(&l) && area2(&l) < area(&big), "{round}");
            assert_eq!(count(&big).0, 1);
            for (r, within) in [(&small, true), (&big, false)] {
                for (a, b, _) in r.iter().flat_map(Path::sides) {
                    for k in 0..=8 {
                        let (gap, inside) = distance(a.lerp(b, k as f64 / 8.0), &l, true);
                        assert!(gap > d - 1e-5 && inside == within, "{round}: {gap} < {d}");
                    }
                }
            }
            // Nothing that has room is left out: sample points.
            for _ in 0..40 {
                let p = dvec2(rng(&mut s) * 5.0 - 2.5, rng(&mut s) * 5.0 - 2.5);
                let kept = inside(p, small.iter().map(|x| &x.pts[..]));
                let (gap, within) = distance(p, &l, true);
                assert!(!kept || (within && gap > d - 1e-5));
                // Mitres reach at most this far around a reflex corner.
                assert!(kept || !within || gap < d * MITRE);
            }
        }
    }

    #[test]
    fn open_chains() {
        let l = poly(&[(0., 0.), (3., 0.), (3., 2.)]);
        let r = chain(&l, 0.5);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].of, [Origin::Edge(0), Origin::Edge(1)]);
        let want = poly(&[(0., 0.5), (2.5, 0.5), (2.5, 2.)]);
        assert!(r[0].pts.iter().zip(&want).all(|(a, b)| a.distance(*b) < 1e-9) && r[0].pts.len() == 3, "{r:?}");
        let r = chain(&l, -0.5);
        let want = poly(&[(0., -0.5), (3.5, -0.5), (3.5, 2.)]);
        assert!(r[0].pts.iter().zip(&want).all(|(a, b)| a.distance(*b) < 1e-9), "{r:?}");
        assert_eq!(r[0].of, [Origin::Edge(0), Origin::Edge(1)]);
        // A closing corner next to a short edge swallows it.
        let r = chain(&poly(&[(0., 0.), (3., 0.), (3., 0.2)]), 0.5);
        assert_eq!((r.len(), &r[0].of[..]), (1, &[Origin::Edge(0)][..]));
        // The bottom of a narrow U disappears between its legs, or stays when there is room.
        let u = poly(&[(0., 3.), (0., 0.), (1., 0.), (1., 3.)]);
        assert_eq!(chain(&u, 0.25)[0].pts.len(), 4);
        assert!(chain(&u, 0.6).iter().flat_map(|p| &p.pts).all(|p| p.y > 2.9 || p.x < 0. || p.x > 1. || p.y < 0.));
        assert_eq!(chain(&u, -1.0)[0].pts.len(), 4);
        // Zigzag: every point at least the distance away.
        let z = poly(&[(0., 0.), (1., 1.), (2., 0.), (2.2, 0.8), (3., 0.), (4., 1.)]);
        for d in [0.1, 0.3, 0.7, -0.1, -0.3, -0.7] {
            for (a, b) in chain(&z, d).iter().flat_map(|p| p.pts.windows(2).map(|w| (w[0], w[1]))) {
                for k in 1..8 {
                    // A band ends square, so beyond the ends there may be less room.
                    let p = a.lerp(b, k as f64 / 8.0);
                    let past = p.distance(z[0]).min(p.distance(z[5])) < d.abs();
                    assert!(past || distance(p, &z, false).0 > d.abs() - 1e-5, "{d}: {p} on {a} {b}");
                }
            }
        }
    }
}
