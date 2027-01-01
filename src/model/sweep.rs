//! Follow me: sweeping a face along a path, with mitred corners.

use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    /// In order; the first is not repeated at the end of a closed path.
    pub points: Vec<DVec3>,
    pub closed: bool,
    /// Per segment: the curve it is part of, or 0.
    pub curve: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SweepError {
    NoPath,
    /// The path forks, or comes in several pieces.
    Forked,
    /// The path runs within the profile's plane.
    Parallel,
    /// The profile is too wide for a bend, or the path turns back on itself.
    Tight,
    /// A closed path in space that brings the profile back turned.
    Twisted,
}

impl Path {
    /// The outer contour of a face.
    pub fn around(m: &Model, face: u32) -> Option<Self> {
        let l = &m.face(face)?.loops[0];
        let curve = |i: usize| m.lookup.get(&key(l[i], l[(i + 1) % l.len()])).and_then(|&e| m.edge(e));
        Some(Self {
            points: l.iter().map(|&v| m.v(v)).collect(),
            closed: true,
            curve: (0..l.len()).map(|i| curve(i).filter(|e| e.curve).map_or(0, |e| e.group)).collect(),
        })
    }
    /// Orders edges into a path.
    pub fn along(m: &Model, edges: &HashSet<u32>) -> Result<Self, SweepError> {
        let mut at: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut left = 0;
        for (_, e) in m.edges().filter(|x| edges.contains(&x.0)) {
            let curve = if e.curve { e.group } else { 0 };
            at.entry(e.a).or_default().push((e.b, curve));
            at.entry(e.b).or_default().push((e.a, curve));
            left += 1;
        }
        if at.values().any(|l| l.len() > 2) {
            return Err(SweepError::Forked);
        }
        let end = at.iter().filter(|x| x.1.len() == 1).map(|x| *x.0).min();
        let first = end.or_else(|| at.keys().copied().min()).ok_or(SweepError::NoPath)?;
        let mut out = Self { points: vec![m.v(first)], closed: end.is_none(), curve: vec![] };
        let (mut last, mut v) = (u32::MAX, first);
        while let Some(&(w, curve)) = at[&v].iter().find(|x| x.0 != last) {
            left -= 1;
            out.curve.push(curve);
            if w == first {
                break;
            }
            out.points.push(m.v(w));
            (last, v) = (v, w);
        }
        if left == 0 { Ok(out) } else { Err(SweepError::Forked) }
    }

    /// In the world, without corners that do not bend.
    fn straightened(&self, xf: &DAffine3) -> Self {
        let mut out = self.clone();
        out.points.iter_mut().for_each(|p| *p = xf.transform_point3(*p));
        let mut i = 0;
        while out.points.len() > 2 && i < out.points.len() {
            let n = out.points.len();
            if !out.closed && (i == 0 || i + 1 == n) {
                i += 1;
                continue;
            }
            let (a, p, b) = (out.points[(i + n - 1) % n], out.points[i], out.points[(i + 1) % n]);
            let flat = p.distance(a) < EPS || (p - a).normalize().dot((b - p).normalize_or_zero()) > 1.0 - 1e-12;
            if flat {
                let (before, after) = ((i + n - 1) % n, i);
                if out.curve[before] != out.curve[after] {
                    out.curve[before] = 0;
                }
                out.points.remove(i);
                out.curve.remove(i);
            } else {
                i += 1;
            }
        }
        out
    }
}

/// A corner of the profile, and the curve that the edge leaving it is part of, or 0.
type Corner = (DVec3, u32);

/// The path prepared for sweeping: a cutting plane at every point.
struct Rail {
    path: Path,
    dirs: Vec<DVec3>,
    planes: Vec<Plane>,
}

impl Rail {
    fn new(path: Path) -> Result<Self, SweepError> {
        let n = path.points.len();
        let segs = if path.closed { n } else { n.saturating_sub(1) };
        if segs < if path.closed { 3 } else { 1 } {
            return Err(SweepError::NoPath);
        }
        let dirs: Vec<DVec3> =
            (0..segs).map(|i| (path.points[(i + 1) % n] - path.points[i]).normalize_or_zero()).collect();
        if dirs.contains(&DVec3::ZERO) {
            return Err(SweepError::NoPath);
        }
        let mut planes = vec![];
        for i in 0..n {
            let into = if path.closed || i > 0 { dirs[(i + segs - 1) % segs] } else { dirs[0] };
            let from = if path.closed || i < segs { dirs[i] } else { into };
            // Corners are mitred on the plane halfway between the two directions.
            let half = into + from;
            if half.length() < 1e-3 {
                return Err(SweepError::Tight);
            }
            planes.push(Plane::new(path.points[i], half));
        }
        Ok(Self { path, dirs, planes })
    }
    /// The segment whose direction the profile is meant for.
    fn segment_at(&self, n: DVec3, profile: &[Corner]) -> Result<usize, SweepError> {
        let facing = |i: usize| self.dirs[i].dot(n).abs();
        let best = (0..self.dirs.len()).map(facing).fold(0.0, f64::max);
        if best < 0.02 {
            return Err(SweepError::Parallel);
        }
        let away = |i: usize| {
            let (a, d) = (self.path.points[i], self.dirs[i]);
            let len = a.distance(self.path.points[(i + 1) % self.path.points.len()]);
            let dist = |q: &Corner| q.0.distance(a + d * (q.0 - a).dot(d).clamp(0.0, len));
            profile.iter().map(dist).fold(f64::INFINITY, f64::min)
        };
        let near = (0..self.dirs.len()).filter(|&i| facing(i) > (best - 0.02).max(0.02));
        near.min_by(|&a, &b| (away(a) - 1e-6).max(0.0).total_cmp(&(away(b) - 1e-6).max(0.0))).ok_or(SweepError::NoPath)
    }
    /// Moves a point along segment `seg` into the plane at point `to`.
    fn slide(&self, q: DVec3, seg: usize, to: usize) -> DVec3 {
        let (d, pl) = (self.dirs[seg], &self.planes[to % self.planes.len()]);
        q - d * (pl.dist(q) / d.dot(pl.n))
    }
    /// The profile cut by the plane at each point of the path.
    fn sections(&self, seg: usize, profile: &[DVec3]) -> Result<Vec<Vec<DVec3>>, SweepError> {
        let n = self.planes.len();
        let slide = |from: &[DVec3], seg: usize, to: usize| -> Vec<DVec3> {
            from.iter().map(|&q| self.slide(q, seg, to)).collect()
        };
        let mut out = vec![vec![]; n];
        out[(seg + 1) % n] = slide(profile, seg, (seg + 1) % n);
        if self.path.closed {
            for k in 1..n {
                let (i, j) = ((seg + k) % n, (seg + k + 1) % n);
                out[j] = slide(&out[i], i, j);
            }
            let again = slide(&out[seg], seg, (seg + 1) % n);
            if again.iter().zip(&out[(seg + 1) % n]).any(|(a, b)| a.distance(*b) > EPS) {
                return Err(SweepError::Twisted);
            }
        } else {
            for i in seg + 1..n - 1 {
                out[i + 1] = slide(&out[i], i, i + 1);
            }
            out[seg] = slide(profile, seg, seg);
            for i in (0..seg).rev() {
                out[i] = slide(&out[i + 1], i, i);
            }
        }
        // On the inner side of a bend that is too tight the profile would run backwards.
        let back = self.dirs.iter().enumerate().any(|(i, d)| {
            let (a, b) = (&out[i], &out[(i + 1) % n]);
            a.iter().zip(b).any(|(p, q)| (*q - *p).dot(*d) < -EPS)
        });
        if back { Err(SweepError::Tight) } else { Ok(out) }
    }
    /// Centre of a closed regular path, which turns things like a lathe, and the direction
    /// away from its axis at the end of segment `seg`.
    fn axis(&self, seg: usize) -> Option<(DVec3, DVec3)> {
        let p = &self.path.points;
        let c = p.iter().sum::<DVec3>() / p.len() as f64;
        let (r, len) = (p[0].distance(c), p[0].distance(p[1]));
        let even = (0..p.len()).all(|i| {
            (p[i].distance(c) - r).abs() < 1e-6 * r && (p[i].distance(p[(i + 1) % p.len()]) - len).abs() < 1e-5 * r
        });
        let n = newell(p).normalize_or_zero();
        let flat = p.iter().all(|q| (*q - c).dot(n).abs() < 1e-6 * r);
        (self.path.closed && even && flat).then(|| (c, self.planes[(seg + 1) % p.len()].n.cross(n)))
    }
}

/// The half of a profile on the outer side of a lathe's axis, provided the other half is
/// (nearly) its mirror image: turning either then gives the same body.
fn half(loops: &[Vec<Corner>], c: DVec3, out: DVec3) -> Option<Vec<Vec<Corner>>> {
    let side = |p: DVec3| (p - c).dot(out);
    let all = || loops.iter().flatten();
    let size = all().map(|p| side(p.0).abs()).fold(0.0, f64::max) * 2.0;
    let near = |q: DVec3| {
        loops.iter().any(|l| {
            (0..l.len()).any(|i| {
                let (a, d) = (l[i].0, l[(i + 1) % l.len()].0 - l[i].0);
                q.distance(a + d * ((q - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)) < 0.02 * size
            })
        })
    };
    if !all().all(|p| near(p.0 - out * (2.0 * side(p.0)))) {
        return None;
    }
    let mut kept = vec![];
    for l in loops {
        let mut k: Vec<Corner> = vec![];
        for i in 0..l.len() {
            let ((p, curve), q) = (l[i], l[(i + 1) % l.len()].0);
            let (s, t) = (side(p), side(q));
            let meet = p + (q - p) * (s / (s - t));
            if s.abs() < EPS {
                k.push((p - out * s, if t > 0.0 { curve } else { 0 }));
            } else if s > 0.0 {
                k.push((p, curve));
                if t < -EPS {
                    k.push((meet, 0));
                }
            } else if t > EPS {
                k.push((meet, curve));
            }
        }
        if k.len() > 2 {
            kept.push(k);
        }
    }
    (!kept.is_empty()).then_some(kept)
}

impl Model {
    /// Sweeps a face along a path. It adds to a solid it runs outside of and carves one it
    /// runs inside of. `xf` places the model in the world, where the mitres are measured.
    pub fn follow(&mut self, profile: u32, path: &Path, xf: &DAffine3) -> Result<(), SweepError> {
        let f = self.face(profile).ok_or(SweepError::NoPath)?.clone();
        let rail = Rail::new(path.straightened(xf))?;
        let mut loops: Vec<Vec<Corner>> = f
            .loops
            .iter()
            .map(|l| {
                let curve = |i: usize| self.edge(self.lookup[&key(l[i], l[(i + 1) % l.len()])]).filter(|e| e.curve).map_or(0, |e| e.group);
                (0..l.len()).map(|i| (xf.transform_point3(self.v(l[i])), curve(i))).collect()
            })
            .collect();
        let n = newell(&loops[0].iter().map(|c| c.0).collect::<Vec<_>>()).normalize_or_zero();
        let seg = rail.segment_at(n, &loops[0])?;
        if n.dot(rail.dirs[seg]) < 0.0 {
            // Contours run counterclockwise around the direction of travel.
            for l in &mut loops {
                l.reverse();
                let curves: Vec<u32> = l.iter().map(|c| c.1).collect();
                (0..l.len()).for_each(|i| l[i].1 = curves[(i + 1) % curves.len()]);
            }
        }
        let flat = |loops: &[Vec<Corner>]| loops.iter().flatten().map(|c| c.0).collect::<Vec<_>>();
        let sections = match rail.sections(seg, &flat(&loops)) {
            Err(SweepError::Tight) => {
                let (c, out) = rail.axis(seg).ok_or(SweepError::Tight)?;
                // Seen in a plane through the axis.
                loops.iter_mut().flatten().for_each(|q| q.0 = rail.slide(q.0, seg, seg + 1));
                loops = half(&loops, c, out).ok_or(SweepError::Tight)?;
                rail.sections(seg, &flat(&loops))?
            }
            s => s?,
        };
        let (mut tube, mitres, inner) = tube(&rail, seg, &loops, &sections, f.color, xf);

        // What the path or the profile consists of may have served its purpose.
        let shell = self.solid_shell();
        let ef = self.edge_faces();
        let on_path = |a: DVec3, b: DVec3| {
            let (m, n) = ((a + b) * 0.5, path.points.len());
            (0..path.curve.len()).any(|i| on_segment(m, path.points[i], path.points[(i + 1) % n]))
        };
        let mut touched: Vec<(DVec3, DVec3)> = self
            .edges()
            .filter(|(i, _)| ef.contains_key(i))
            .map(|(_, e)| (self.v(e.a), self.v(e.b)))
            .filter(|&(a, b)| on_path(a, b))
            .collect();
        let around: Vec<(DVec3, DVec3)> =
            self.face_edges(&f).filter_map(|e| self.edge(e)).map(|e| (self.v(e.a), self.v(e.b))).collect();
        let whole = Marks::of(tube.faces.len(), &tube.faces().map(|x| x.0).collect::<Vec<_>>());
        // A sheet that only served as the path would be left over inside the new solid.
        let swallowed = self.faces().find(|(i, g)| {
            let b = self.plane(g).basis();
            !shell.contains(i)
                && *i != profile
                && g.loops[0].iter().all(|&v| path.points.iter().any(|p| p.distance(self.v(v)) < EPS))
                && interior_point(&self.loops2(g, &b))
                    .is_some_and(|q| tube.encloses(&whole, b.o + b.u * q.x + b.v * q.y))
        });
        let swallowed = swallowed.map(|x| x.0);
        for i in swallowed.into_iter().chain((!shell.contains(&profile)).then_some(profile)) {
            self.faces.take(i as usize);
        }

        let sheets = Marks::of(self.faces.len(), &self.faces().map(|x| x.0).filter(|i| !shell.contains(i)).collect::<Vec<_>>());
        let carve = self.encloses(&shell, inner);
        touched.extend(tube.edges().filter(|(i, _)| !mitres.contains(i)).map(|(_, e)| (tube.v(e.a), tube.v(e.b))));
        // Its curves must not run into ours.
        tube.renumber_curves(self.next_group());
        tube.tag_untagged(self.ink);
        self.graft(&tube, carve, &sheets);
        if self.face(profile).is_none() {
            touched.extend(around);
        }
        self.tidy(&touched, HashSet::new());
        // Corners that were cut away, or lie within a side that has become one with a wall.
        let used = self.edge_faces();
        let sharp: Vec<_> = mitres.iter().filter_map(|&e| tube.edge(e)).map(|e| (tube.v(e.a), tube.v(e.b))).collect();
        let on = |e: &Edge| {
            let m = (self.v(e.a) + self.v(e.b)) * 0.5;
            sharp.iter().any(|&(a, b)| on_segment(m, a, b))
        };
        let bare: HashSet<u32> = self.edges().filter(|(i, e)| !used.contains_key(i) && on(e)).map(|x| x.0).collect();
        let mut ends: HashSet<u32> = bare.iter().filter_map(|&e| self.edge(e)).flat_map(|e| [e.a, e.b]).collect();
        ends.extend(f.loops.iter().flatten());
        self.erase_edges(&bare);
        self.tidy(&[], ends);
        Ok(())
    }

    /// Joins a closed body to the model, or takes it away, assuming that it does not cross
    /// the surface of what is there but may share parts of it.
    fn graft(&mut self, body: &Model, carve: bool, sheets: &Marks) {
        let boxed = |a: DVec3, b: DVec3| (a.min(b) - EPS, a.max(b) + EPS);
        let meets = |x: &(DVec3, DVec3), y: &(DVec3, DVec3)| x.0.cmple(y.1).all() && y.0.cmple(x.1).all();
        let old: Vec<(DVec3, DVec3)> = self.edges().map(|(_, e)| boxed(self.v(e.a), self.v(e.b))).collect();
        let ends: Vec<(DVec3, DVec3)> = self.edges().map(|(_, e)| (self.v(e.a), self.v(e.b))).collect();
        let used = self.edge_faces();
        let loose: HashSet<u32> = self.edges().map(|x| x.0).filter(|e| !used.contains_key(e)).collect();
        let walls: Vec<(Plane, (DVec3, DVec3))> = self
            .faces()
            .map(|(_, f)| {
                let pts = || f.loops[0].iter().map(|&v| self.v(v));
                let (lo, hi) = (pts().fold(DVec3::INFINITY, DVec3::min), pts().fold(DVec3::NEG_INFINITY, DVec3::max));
                (self.plane(f), boxed(lo, hi))
            })
            .collect();

        // Most of a body touches nothing and can be copied as it is.
        let ids: HashMap<u32, u32> = body
            .verts()
            .map(|(i, p)| {
                let free = !old.iter().any(|b| meets(b, &(p, p)));
                (i, if free { self.push_vertex(p) } else { self.add_vertex(p) })
            })
            .collect();
        for (_, e) in body.edges() {
            let (a, b) = (body.v(e.a), body.v(e.b));
            if old.iter().any(|o| meets(o, &boxed(a, b))) {
                for i in self.with_pen(e.group, |m| m.insert_segment(a, b, e.soft, e.curve)) {
                    // Along a mere guide line the new surface decides.
                    if loose.contains(&i) {
                        self.edges[i as usize].as_mut().unwrap().soft = e.soft;
                    }
                }
            } else {
                self.add_edge_like(ids[&e.a], ids[&e.b], *e);
            }
        }
        let mut shared: Vec<(Plane, Vec<Patch>)> = vec![];
        for (_, f) in body.faces() {
            let pl = body.plane(f);
            let pts = || f.loops[0].iter().map(|&v| body.v(v));
            let own = boxed(pts().fold(DVec3::INFINITY, DVec3::min), pts().fold(DVec3::NEG_INFINITY, DVec3::max));
            let mut new = Face { loops: f.loops.iter().map(|l| l.iter().map(|v| ids[v]).collect()).collect(), ..f.clone() };
            let whole = new.loops.iter().all(|l| {
                (0..l.len()).all(|i| self.lookup.contains_key(&key(l[i], l[(i + 1) % l.len()])))
            });
            let alone = whole
                && !walls.iter().any(|(w, b)| w.same(&pl) && meets(b, &own))
                && !old.iter().zip(&ends).any(|(b, (p, q))| meets(b, &own) && pl.contains(*p) && pl.contains(*q));
            if carve {
                new.n = -new.n;
                new.loops.iter_mut().for_each(|l| l.reverse());
            }
            if alone {
                self.faces.push(new);
                continue;
            }
            let patch = Patch { loops: body.loops3(f), n: new.n, color: f.color, union: false };
            match shared.iter_mut().find(|s| s.0.same(&pl)) {
                Some(s) => s.1.push(patch),
                None => shared.push((pl, vec![patch])),
            }
        }
        for (pl, patches) in shared {
            self.replan_over(&pl, &HashSet::new(), &patches, sheets);
        }
    }
}

/// The swept body on its own, in the model's coordinates, its edges at sharp corners of
/// the path, which stay visible on flat sides too, and a point inside it.
fn tube(
    rail: &Rail,
    seg: usize,
    loops: &[Vec<Corner>],
    sections: &[Vec<DVec3>],
    color: crate::material::Paints,
    xf: &DAffine3,
) -> (Model, HashSet<u32>, DVec3) {
    let (inv, turned) = (xf.inverse(), mirrored(xf));
    let (mut m, n, closed) = (Model::default(), sections.len(), rail.path.closed);
    let mut ids: Vec<Vec<u32>> = vec![];
    for (i, s) in sections.iter().enumerate() {
        let row = s.iter().enumerate().map(|(k, &p)| {
            // On the axis of a turned shape all sections meet.
            let same = [i.wrapping_sub(1), 0].into_iter().find(|&j| j < i && sections[j][k].distance(p) < EPS);
            same.map_or_else(|| m.push_vertex(inv.transform_point3(p)), |j| ids[j][k])
        });
        let row = row.collect();
        ids.push(row);
    }
    let face = |m: &mut Model, mut loops: Vec<Vec<u32>>| {
        for l in &mut loops {
            l.dedup();
            while l.len() > 1 && l[0] == l[l.len() - 1] {
                l.pop();
            }
            if turned {
                l.reverse();
            }
        }
        loops.retain(|l| l.len() > 2);
        let Some(l) = loops.first() else { return };
        let n = newell(&l.iter().map(|&v| m.v(v)).collect::<Vec<_>>());
        if n.length() > 1e-12 {
            m.faces.push(Face { loops, n: n.normalize(), color, hidden: 0, tag: 0 });
        }
    };
    // Every visible section of a curve, and every line a corner leaves along one, is a curve.
    let mut curves: HashMap<(u32, usize, bool), u32> = HashMap::new();
    let mut edge = |m: &mut Model, [a, b]: [u32; 2], soft: bool, of: (u32, usize, bool)| {
        let next = curves.len() as u32 + 1;
        let group = if of.0 > 0 && !soft { *curves.entry(of).or_insert(next) } else { 0 };
        m.with_pen(group, |m| m.add_edge(a, b, soft, group > 0))
    };
    let mut mitres = HashSet::new();
    let mut start = 0;
    let mut rings = vec![];
    for l in loops {
        rings.push((start, l));
        start += l.len();
    }
    for i in 0..n {
        let last = !closed && i + 1 == n;
        let smooth = (closed || i > 0 && !last) && rail.path.curve[i] > 0 && rail.path.curve[i] == rail.path.curve[(i + n - 1) % n];
        let j = (i + 1) % n;
        for &(o, l) in &rings {
            for k in 0..l.len() {
                let (a, b) = (o + k, o + (k + 1) % l.len());
                let bent = l[k].1 > 0 && l[k].1 == l[(k + l.len() - 1) % l.len()].1;
                if ids[i][a] != ids[i][b] {
                    let e = edge(&mut m, [ids[i][a], ids[i][b]], smooth, (l[k].1, i, true));
                    if !smooth && (closed || i > 0 && !last) {
                        mitres.insert(e);
                    }
                }
                if last {
                    continue;
                }
                if ids[i][a] != ids[j][a] {
                    edge(&mut m, [ids[i][a], ids[j][a]], bent, (rail.path.curve[i], a, false));
                }
                face(&mut m, vec![vec![ids[i][a], ids[i][b], ids[j][b], ids[j][a]]]);
            }
        }
    }
    if !closed {
        let ring = |i: usize| rings.iter().map(|(o, l)| ids[i][*o..o + l.len()].to_vec()).collect::<Vec<_>>();
        let mut near = ring(0);
        near.iter_mut().for_each(|l| l.reverse());
        face(&mut m, near);
        face(&mut m, ring(n - 1));
    }
    // Halfway along the segment the profile belongs to.
    let (pl, next) = (&rail.planes[seg], &rail.planes[(seg + 1) % n]);
    let (b, d) = (pl.basis(), rail.dirs[seg]);
    let flat: Vec<Vec<DVec2>> =
        rings.iter().map(|(o, l)| sections[seg][*o..o + l.len()].iter().map(|&p| b.to2(p)).collect()).collect();
    let q = interior_point(&flat).unwrap_or_default();
    let q = b.o + b.u * q.x + b.v * q.y;
    let inner = q - d * (next.dist(q) / d.dot(next.n) * 0.5);
    (m, mitres, inv.transform_point3(inner))
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use glam::DQuat;
    use std::f64::consts::{PI, TAU};

    fn circle(m: &mut Model, c: DVec3, x: DVec3, y: DVec3, n: usize) {
        let pts: Vec<DVec3> = (0..n)
            .map(|i| {
                let (s, k) = (i as f64 / n as f64 * TAU).sin_cos();
                c + x * k + y * s
            })
            .collect();
        ring(m, &pts, true);
    }
    /// The face whose plane contains the direction `up` and has normal along `n`.
    fn facing(m: &Model, n: DVec3) -> u32 {
        m.faces().filter(|(_, f)| f.n.dot(n).abs() > 0.999).min_by(|a, b| m.area(a.1).total_cmp(&m.area(b.1))).unwrap().0
    }
    fn curves(m: &Model, z: f64) -> HashSet<u32> {
        m.edges().filter(|(_, e)| e.curve && m.v(e.a).z == z && m.v(e.b).z == z).map(|x| x.0).collect()
    }
    fn ngon(n: usize, r: f64) -> f64 {
        n as f64 * 0.5 * r * r * (TAU / n as f64).sin()
    }
    /// Volume of a regular `n`-fold turned shape per unit of area at distance `r` from the axis.
    fn turn(n: usize, r: f64) -> f64 {
        n as f64 * (TAU / n as f64).sin() * r
    }

    #[test]
    fn a_mitred_frame() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 4., 3., 0.);
        let path = Path::around(&m, facing(&m, DVec3::Z)).unwrap();
        let sheet = facing(&m, DVec3::Z);
        m.erase_faces([sheet]);
        // Drawn in the middle of a side, outside of the path, touching it.
        ring(&mut m, &[p(1., 0., 0.), p(1., -0.2, 0.), p(1., -0.2, 0.3), p(1., 0., 0.3)], false);
        let f = facing(&m, DVec3::X);
        m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
        // The area times the length of the way its middle goes.
        solid(&m, 0.06 * 2. * (4.2 + 3.2));
        assert_eq!(count(&m), (16, 32, 16));
        let (lo, hi) = m.bounds().unwrap();
        assert!(lo.distance(p(-0.2, -0.2, 0.)) + hi.distance(p(4.2, 3.2, 0.3)) < 1e-9);
    }

    #[test]
    fn a_torus_and_a_sphere() {
        let mut m = Model::default();
        circle(&mut m, DVec3::ZERO, DVec3::X * 2., DVec3::Y * 2., 24);
        circle(&mut m, p(2., 0., 0.), DVec3::X * 0.5, DVec3::Z * 0.5, 16);
        let path = Path::along(&m, &curves(&m, 0.)).unwrap();
        assert!(path.closed && path.points.len() == 24);
        let f = facing(&m, DVec3::Y);
        m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
        // The disc within the path is no part of the ring.
        let ring_only = m.extract(&m.solid_shell().iter().collect(), &HashSet::new());
        solid(&ring_only, ngon(16, 0.5) * turn(24, 2.0));
        assert!((ring_only.volume().unwrap() / (2. * PI * PI * 2. * 0.25) - 1.0).abs() < 0.05);
        assert!(ring_only.edges().filter(|(_, e)| !e.soft).count() <= 24);

        // Two circles about the same centre.
        for lift in [0.0, 1.5] {
            let mut m = Model::default();
            circle(&mut m, p(0., 0., lift), DVec3::X, DVec3::Y, 24);
            circle(&mut m, DVec3::ZERO, DVec3::X, DVec3::Z, 24);
            let disc = facing(&m, DVec3::Z);
            let path = Path::around(&m, disc).unwrap();
            let f = facing(&m, DVec3::Y);
            m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
            let body = m.extract(&m.solid_shell().iter().collect(), &HashSet::new());
            // First moment of the half profile about the axis.
            let half: f64 = (-6..6)
                .map(|i| {
                    let (a, b) = ((i as f64 * TAU / 24.).sin_cos(), ((i + 1) as f64 * TAU / 24.).sin_cos());
                    (a.1 + b.1) * (a.1 * b.0 - b.1 * a.0) / 6.
                })
                .sum();
            solid(&body, half * turn(24, 1.0));
            assert!((body.volume().unwrap() / (4. / 3. * PI) - 1.0).abs() < 0.03);
            assert!(body.edges().all(|(_, e)| e.soft));
            // The disc has disappeared inside the sphere, or stays outside of it.
            assert_eq!(count(&m) == count(&body), lift == 0.0);
        }
    }

    #[test]
    fn an_open_path_in_space() {
        let mut m = Model::default();
        let pts = [p(0., 0., 0.), p(3., 0., 0.), p(3., 2., 0.), p(3., 2., 4.)];
        m.draw(&pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>(), false);
        let path = Path::along(&m, &m.edges().map(|x| x.0).collect()).unwrap();
        assert!(!path.closed && path.points.len() == 4);
        ring(&mut m, &[p(0., -0.1, -0.1), p(0., 0.1, -0.1), p(0., 0.1, 0.1), p(0., -0.1, 0.1)], false);
        let f = facing(&m, DVec3::X);
        m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
        let body = m.extract(&m.solid_shell().iter().collect(), &HashSet::new());
        solid(&body, 0.04 * 9.0);
        assert_eq!(count(&body), (16, 28, 14));
        // The path itself is still there, inside.
        assert_eq!(m.edges().count(), 31);
    }

    #[test]
    fn slanted_profiles_are_projected() {
        let mut m = Model::default();
        // Leaning by 45 degrees: seen along the path it is 0.2 wide, not 0.283.
        ring(&mut m, &[p(0., 0., 0.), p(0.2, 0.2, 0.), p(0.2, 0.2, 0.1), p(0., 0., 0.1)], false);
        let path = Path { points: vec![p(0., 0., 0.), p(5., 0., 0.)], closed: false, curve: vec![0] };
        let f = m.faces().next().unwrap().0;
        m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
        solid(&m, 0.02 * 5.0);
        assert_eq!(m.bounds().map(|b| (b.0.x, b.1.x)), Some((0., 5.)));
    }

    /// A 2 x 2 x 2 box and a quarter-round profile at its upper front edge, outside of it or in the wall x = 0.
    fn table(outside: bool) -> (Model, u32, f64) {
        let mut m = cube();
        let k = 8;
        // In the wall what a rounded edge leaves over; outside a quarter disc below the edge.
        let pts: Vec<DVec3> = (0..=k)
            .map(|i| {
                let (s, c) = (i as f64 / k as f64 * PI / 2.).sin_cos();
                if outside { p(1., -0.3 * s, 2. - 0.3 * c) } else { p(0., 0.3 - 0.3 * c, 1.7 + 0.3 * s) }
            })
            .collect();
        let corner = if outside { p(1., 0., 2.) } else { p(0., 0., 2.) };
        let arc: Vec<_> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        m.draw(&arc, true);
        m.draw(&[(pts[k], corner), (corner, pts[0])], false);
        let f = m.faces().filter(|(_, f)| f.n.x.abs() > 0.99).min_by(|a, b| m.area(a.1).total_cmp(&m.area(b.1))).unwrap();
        let area = m.area(f.1);
        assert!(area < 0.08);
        let f = f.0;
        (m, f, area)
    }

    #[test]
    fn mouldings_carve_and_add() {
        for outside in [false, true] {
            let (mut m, f, area) = table(outside);
            let first: f64 = {
                // Distance of the profile's middle from the wall it runs along.
                let l: Vec<DVec3> = m.loops3(m.face(f).unwrap()).remove(0);
                let s: f64 = (0..l.len())
                    .map(|i| (l[i].y + l[(i + 1) % l.len()].y) * (l[i].y * l[(i + 1) % l.len()].z - l[(i + 1) % l.len()].y * l[i].z))
                    .sum();
                (s / 6.0 / area).abs()
            };
            let top = m.faces().find(|(_, f)| f.n.z > 0.99).unwrap().0;
            let path = Path::around(&m, top).unwrap();
            m.follow(f, &path, &DAffine3::IDENTITY).unwrap();
            let way = if outside { 8. + 8. * first } else { 8. - 8. * first };
            solid(&m, if outside { 8. + area * way } else { 8. - area * way });
            let top: f64 = m.faces().filter(|(_, f)| f.n.z > 0.9999).map(|(_, f)| m.area(f)).sum();
            let side: f64 = if outside { 2.6 } else { 1.4 };
            assert!((top - side * side).abs() < 1e-9, "{top}");
            // Smooth across the moulding, sharp at its mitres.
            assert_eq!(m.edges().filter(|(_, e)| e.soft).count(), 4 * 7);
        }
    }

    #[test]
    fn measured_in_the_world() {
        // The same frame built in a turned, stretched and mirrored group.
        let xf = DAffine3::from_scale_rotation_translation(p(-0.5, 1.0, 1.5), DQuat::from_rotation_z(0.6), p(3., 1., 0.5));
        let mut w = Model::default();
        ring(&mut w, &[p(0., 0., 0.), p(3., 0., 0.), p(4., 2., 0.), p(0., 3., 0.)], false);
        ring(&mut w, &[p(1., 0., 0.), p(1., -0.2, 0.), p(1., -0.2, 0.3), p(1., 0., 0.3)], false);
        let mut l = w.clone();
        l.transform(&w.verts().map(|v| v.0).collect(), &xf.inverse());
        let run = |m: &mut Model, xf: &DAffine3| {
            let area = |f: &Face| m.area(f);
            let sheet = m.faces().max_by(|a, b| area(a.1).total_cmp(&area(b.1))).unwrap().0;
            let path = Path::around(m, sheet).unwrap();
            m.erase_faces([sheet]);
            let f = m.faces().next().unwrap().0;
            m.follow(f, &path, xf).unwrap();
        };
        run(&mut w, &DAffine3::IDENTITY);
        run(&mut l, &xf);
        let v = w.volume().unwrap();
        solid(&w, v);
        solid(&l, v / 0.75);
        l.transform(&l.verts().map(|v| v.0).collect(), &xf);
        for (_, q) in l.verts() {
            assert!(w.verts().any(|(_, r)| r.distance(q) < 1e-9));
        }
    }

    #[test]
    fn what_cannot_be_swept() {
        let mut m = Model::default();
        rect(&mut m, 0., 0., 1., 1., 0.);
        let f = m.faces().next().unwrap().0;
        let path = |pts: &[DVec3], closed: bool| Path {
            points: pts.to_vec(),
            closed,
            curve: vec![0; pts.len() - !closed as usize],
        };
        let run = |x: Path| m.clone().follow(f, &x, &DAffine3::IDENTITY);
        assert_eq!(run(path(&[p(0., 0., 0.), p(5., 0., 0.)], false)), Err(SweepError::Parallel));
        assert_eq!(run(path(&[p(0., 0., 0.)], false)), Err(SweepError::NoPath));
        assert_eq!(run(path(&[p(0., 0., 0.), p(0., 0., 0.)], false)), Err(SweepError::NoPath));
        assert_eq!(run(path(&[p(0., 0., 0.), p(0., 0., 5.), p(0., 0., 1.)], false)), Err(SweepError::Tight));
        // A bend with less room than the profile is wide.
        let hook = [p(0., 0., 0.), p(0., 0., 0.3), p(5., 0., 0.3), p(5., 0., 0.)];
        assert_eq!(run(path(&hook, false)), Err(SweepError::Tight));
        let loop3 = [p(0., 0., 0.), p(0., 0., 5.), p(5., 0., 5.), p(5., 4., 1.)];
        assert_eq!(run(path(&loop3, true)), Err(SweepError::Twisted));
        assert!(run(path(&[p(0., 0., 0.), p(0., 0., 5.), p(-5., 0., 5.)], false)).is_ok());
        // Forks and separate pieces are no path.
        m.draw(&[(p(0., 0., 0.), p(0., 0., 1.))], false);
        let all = m.edges().map(|x| x.0).collect();
        assert_eq!(Path::along(&m, &all), Err(SweepError::Forked));
        rect(&mut m, 5., 5., 6., 6., 0.);
        let two = m.edges().map(|x| x.0).filter(|e| m.v(m.edge(*e).unwrap().a).z == 0. && m.v(m.edge(*e).unwrap().b).z == 0.);
        assert_eq!(Path::along(&m, &two.collect()), Err(SweepError::Forked));
        assert_eq!(Path::along(&m, &HashSet::new()), Err(SweepError::NoPath));
    }
}
