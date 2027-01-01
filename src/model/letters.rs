//! Solid bodies from closed contours in a plane, such as those of letters.

use super::*;
use crate::fonts::Outline;

impl Model {
    /// What the contours enclose, on the ground: raised by `depth` into a closed body, or as
    /// faces looking up when that is 0. Contours may contain and cross each other; the
    /// inside is where they wind around a point in sum. Without `filled` only lines are drawn.
    pub fn letters(contours: &[Outline], depth: f64, filled: bool) -> Model {
        let mut out = Model::default();
        for cluster in clusters(contours) {
            let (flat, smooth) = region(&cluster, filled);
            out.raise(&flat, &smooth, if filled { depth } else { 0.0 });
        }
        out.reindex();
        out.renumber_curves(1);
        out
    }

    /// Adds a flat model with its copy `depth` above it, and walls between.
    fn raise(&mut self, flat: &Model, smooth: &HashSet<u32>, depth: f64) {
        let (group, curves) = (self.edges().map(|(_, e)| e.group).max().unwrap_or(0), flat.next_group());
        let levels: &[f64] = if depth > 0.0 { &[0.0, depth] } else { &[0.0] };
        let mut at: Vec<HashMap<u32, u32>> = vec![];
        for (i, z) in levels.iter().enumerate() {
            let ids: HashMap<u32, u32> = flat.verts().map(|(v, p)| (v, self.push_vertex(p + DVec3::Z * *z))).collect();
            for (_, e) in flat.edges() {
                let own = if e.group > 0 { group + e.group + curves * i as u32 } else { 0 };
                self.edges.push(Some(Edge { a: ids[&e.a], b: ids[&e.b], group: own, ..*e }));
            }
            at.push(ids);
        }
        let face = |loops: Vec<Vec<u32>>, n| Some(Face { loops, n, color: Default::default(), hidden: 0, tag: 0 });
        for (_, f) in flat.faces() {
            let on = |level: &HashMap<u32, u32>| f.loops.iter().map(|l| l.iter().map(|v| level[v]).collect()).collect::<Vec<Vec<u32>>>();
            self.faces.push(face(on(&at[at.len() - 1]), DVec3::Z));
            let [low, high] = &at[..] else { continue };
            let mut base = on(low);
            base.iter_mut().for_each(|l| l.reverse());
            self.faces.push(face(base, DVec3::NEG_Z));
            for l in &f.loops {
                for (i, a) in l.iter().enumerate() {
                    let b = &l[(i + 1) % l.len()];
                    let across = (flat.v(*b) - flat.v(*a)).cross(DVec3::Z).normalize();
                    self.faces.push(face(vec![vec![low[a], low[b], high[b], high[a]]], across));
                }
            }
        }
        if let [low, high] = &at[..] {
            for (v, _) in flat.verts() {
                self.edges.push(Some(Edge { a: low[&v], b: high[&v], soft: smooth.contains(&v), curve: false, group: 0, hidden: 0, tag: 0 }));
            }
        }
    }
}

/// Contours that have nothing to do with each other are quicker to deal with apart.
fn clusters(contours: &[Outline]) -> Vec<Vec<&Outline>> {
    let boxed = |o: &Outline| o.points.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    let mut out: Vec<(DVec2, DVec2, Vec<&Outline>)> = vec![];
    for o in contours {
        let (mut lo, mut hi) = boxed(o);
        let mut own = vec![];
        // Growing by one may reach another.
        while let Some(i) = out.iter().position(|c| c.0.cmple(hi + EPS * 9.0).all() && c.1.cmpge(lo - EPS * 9.0).all()) {
            let c = out.remove(i);
            (lo, hi) = (lo.min(c.0), hi.max(c.1));
            own.extend(c.2);
        }
        own.push(o);
        out.push((lo, hi, own));
    }
    out.into_iter().map(|c| c.2).collect()
}

/// The faces that contours enclose, and the vertices they pass through smoothly.
fn region(contours: &[&Outline], filled: bool) -> (Model, HashSet<u32>) {
    let mut m = Model::default();
    let mut smooth: Vec<DVec3> = vec![];
    for o in contours {
        // What is too close together would be welded.
        let mut keep: Vec<usize> = vec![];
        for i in 0..o.points.len() {
            if keep.last().is_none_or(|&j| o.points[i].distance(o.points[j]) > EPS * 4.0) {
                keep.push(i);
            }
        }
        while keep.len() > 1 && o.points[keep[0]].distance(o.points[keep[keep.len() - 1]]) <= EPS * 4.0 {
            keep.pop();
        }
        if keep.len() < 3 {
            continue;
        }
        // One curve should not be cut where the contour happens to begin.
        let corner = keep.iter().position(|&i| !o.smooth[i] || !o.curved[i]).unwrap_or(0);
        keep.rotate_left(corner);
        let (mut group, mut joined) = (m.next_group(), false);
        for (k, &i) in keep.iter().enumerate() {
            let (a, b) = (o.points[i].extend(0.0), o.points[keep[(k + 1) % keep.len()]].extend(0.0));
            if o.smooth[i] {
                smooth.push(a);
            }
            if !(joined && o.smooth[i]) {
                group += 1;
            }
            joined = o.curved[i];
            m.with_pen(if o.curved[i] { group } else { 0 }, |m| m.insert_segment(a, b, false, o.curved[i]));
        }
    }
    let ground = Plane::new(DVec3::ZERO, DVec3::Z);
    if filled {
        let all = m.edges().map(|e| e.0).collect();
        m.replan(&ground, &all, &[]);
        let b = ground.basis();
        let wound = |p: DVec2| contours.iter().map(|o| winding(p, &o.points)).sum::<i32>() != 0;
        let hollow: Vec<u32> =
            m.faces().filter(|(_, f)| interior_point(&m.loops2(f, &b)).is_none_or(|p| !wound((b.o + b.u * p.x + b.v * p.y).truncate()))).map(|f| f.0).collect();
        hollow.into_iter().for_each(|i| m.faces[i as usize] = None);
        let of = m.edge_faces();
        let inner = m.edges().map(|e| e.0).filter(|e| of.get(e).is_none_or(|f| f.len() != 1)).collect();
        m.erase_edges(&inner);
    }
    let at: HashSet<u32> = smooth.into_iter().filter_map(|p| m.vertex_at(p)).collect();
    let mut ends: HashMap<u32, u32> = HashMap::new();
    m.edges().flat_map(|(_, e)| [e.a, e.b]).for_each(|v| *ends.entry(v).or_default() += 1);
    (m, at.into_iter().filter(|v| ends.get(v) == Some(&2)).collect())
}

/// How often a contour goes around a point.
fn winding(p: DVec2, l: &[DVec2]) -> i32 {
    let mut n = 0;
    for (i, a) in l.iter().enumerate() {
        let b = l[(i + 1) % l.len()];
        let left = (b - *a).perp_dot(p - *a);
        if a.y <= p.y && b.y > p.y && left > 0.0 {
            n += 1;
        } else if a.y > p.y && b.y <= p.y && left < 0.0 {
            n -= 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{Align, bundled};
    use glam::dvec2;

    fn square(x: f64, y: f64, s: f64, left: bool) -> Outline {
        let mut points = vec![dvec2(x, y), dvec2(x + s, y), dvec2(x + s, y + s), dvec2(x, y + s)];
        if !left {
            points.reverse();
        }
        Outline { points, curved: vec![false; 4], smooth: vec![false; 4] }
    }
    fn closed(m: &Model) {
        assert!(m.edge_faces().values().all(|f| f.len() % 2 == 0), "every edge has faces on both sides");
        assert_eq!(m.edge_faces().len(), m.edges().count());
        for (_, f) in m.faces() {
            let l: Vec<DVec3> = f.loops[0].iter().map(|&v| m.v(v)).collect();
            assert!(newell(&l).normalize().dot(f.n) > 1.0 - 1e-9);
        }
    }

    #[test]
    fn rings_crossings_and_islands() {
        // A ring with an island, overlapped by another square that turns the same way.
        let o = [square(0., 0., 4., true), square(1., 1., 2., false), square(1.5, 1.5, 1., true), square(3.5, 3.5, 2., true)];
        let m = Model::letters(&o, 0.5, true);
        closed(&m);
        let area = 16. - 4. + 1. + 4. - 0.25;
        assert!((m.volume().unwrap() - area * 0.5).abs() < 1e-9, "{:?}", m.volume());
        // Top and bottom of two pieces, and walls: 8 with the corner that was added, 4, and 4.
        assert_eq!(m.faces().count(), 4 + 8 + 4 + 4);
        let flat = Model::letters(&o, 0.0, true);
        assert_eq!(flat.faces().count(), 2);
        assert!(flat.faces().all(|(_, f)| f.n == DVec3::Z));
        assert!((flat.faces().map(|f| flat.area(f.1)).sum::<f64>() - area).abs() < 1e-9);
        let lines = Model::letters(&o, 0.5, false);
        assert_eq!((lines.faces().count(), lines.bounds().unwrap().1.z), (0, 0.0));
    }

    #[test]
    fn words_are_closed_bodies() {
        for f in bundled() {
            for height in [0.01, 0.3, 50.0] {
                let o = f.outline("Ağaç & Öykü\n%80 @ŞİB8", Align::Centre, height).unwrap();
                let m = Model::letters(&o, height * 0.2, true);
                closed(&m);
                let flat = Model::letters(&o, 0.0, true);
                let area: f64 = flat.faces().map(|f| flat.area(f.1)).sum();
                assert!((m.volume().unwrap() / (area * height * 0.2) - 1.0).abs() < 1e-6, "{} {height}", f.family);
                assert!(m.edges().any(|e| e.1.soft) && m.edges().any(|e| e.1.group > 0));
                let again = Model::from_json(&serde_json::to_string(&m).unwrap()).unwrap();
                assert_eq!(again.faces().count(), m.faces().count());
            }
        }
    }
}
