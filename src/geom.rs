//! Small geometric helpers shared by the kernel, the tools and the renderer.

use glam::{DVec2, DVec3};

/// Points closer than this (in metres) are the same point.
pub const EPS: f64 = 1e-5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plane {
    pub n: DVec3,
    pub d: f64,
}

impl Plane {
    pub fn new(p: DVec3, n: DVec3) -> Self {
        let n = n.normalize();
        Self { n, d: n.dot(p) }
    }

    pub fn dist(&self, p: DVec3) -> f64 {
        self.n.dot(p) - self.d
    }

    pub fn contains(&self, p: DVec3) -> bool {
        self.dist(p).abs() < EPS
    }

    pub fn same(&self, o: &Plane) -> bool {
        let c = self.n.dot(o.n);
        c.abs() > 1.0 - 1e-10 && (self.d - o.d * c.signum()).abs() < EPS
    }

    pub fn basis(&self) -> Basis {
        Basis::new(self.n * self.d, self.n)
    }
}

/// Orthonormal 2D frame embedded in 3D; `u × v = n`.
#[derive(Clone, Copy, Debug)]
pub struct Basis {
    pub o: DVec3,
    pub u: DVec3,
    pub v: DVec3,
}

impl Basis {
    /// Horizontal planes get world X/Y; every other plane gets a horizontal `u`.
    pub fn new(o: DVec3, n: DVec3) -> Self {
        let n = n.normalize();
        let u = if n.z.abs() > 1.0 - 1e-9 { DVec3::X } else { DVec3::Z.cross(n).normalize() };
        Self { o, u, v: n.cross(u) }
    }

    pub fn to2(&self, p: DVec3) -> DVec2 {
        let r = p - self.o;
        DVec2::new(r.dot(self.u), r.dot(self.v))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub o: DVec3,
    pub d: DVec3,
}

impl Ray {
    pub fn at(&self, t: f64) -> DVec3 {
        self.o + self.d * t
    }

    /// Distance along the ray to the plane, in either direction.
    pub fn plane(&self, p: &Plane) -> Option<f64> {
        let k = p.n.dot(self.d);
        (k.abs() > 1e-9).then(|| -p.dist(self.o) / k)
    }

    /// Parameter on the line `p + s*dir` (unit `dir`) that is closest to this ray.
    pub fn closest_on_line(&self, p: DVec3, dir: DVec3) -> Option<f64> {
        let b = self.d.dot(dir);
        let k = 1.0 - b * b;
        if k < 1e-9 {
            return None;
        }
        let w = p - self.o;
        Some((b * self.d.dot(w) - dir.dot(w)) / k)
    }

    pub fn triangle(&self, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
        let (e1, e2) = (b - a, c - a);
        let h = self.d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-14 {
            return None;
        }
        let s = self.o - a;
        let u = s.dot(h) / det;
        if !(-1e-9..=1.0 + 1e-9).contains(&u) {
            return None;
        }
        let q = s.cross(e1);
        let v = self.d.dot(q) / det;
        if v < -1e-9 || u + v > 1.0 + 1e-9 {
            return None;
        }
        let t = e2.dot(q) / det;
        (t > 1e-9).then_some(t)
    }
}

/// Newell normal; its length is twice the polygon's area.
pub fn newell(pts: &[DVec3]) -> DVec3 {
    let o = pts[0];
    (0..pts.len()).map(|i| (pts[i] - o).cross(pts[(i + 1) % pts.len()] - o)).sum()
}

pub fn area2(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() * 0.5
}

/// Even-odd test over several contours, so holes work without special casing.
pub fn inside<'a>(p: DVec2, loops: impl IntoIterator<Item = &'a [DVec2]>) -> bool {
    let mut c = false;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                c = !c;
            }
        }
    }
    c
}

/// Triangulates contours (first is the outer one); indices refer to the
/// concatenation of all contours.
/// Triangles and convex quads (most faces) need no ear clipping.
pub fn simple(l: &[DVec2]) -> Option<&'static [[usize; 3]]> {
    let turn = |i: usize| (l[(i + 1) % l.len()] - l[i]).perp_dot(l[(i + 2) % l.len()] - l[i]);
    match l.len() {
        3 if turn(0) > 0.0 => Some(&[[0, 1, 2]]),
        4 if turn(0) > 0.0 && turn(1) > 0.0 && turn(2) > 0.0 && turn(3) > 0.0 => Some(&[[0, 1, 2], [0, 2, 3]]),
        _ => None,
    }
}

pub fn triangulate(loops: &[Vec<DVec2>]) -> Vec<[usize; 3]> {
    if let [l] = loops
        && let Some(t) = simple(l)
    {
        return t.to_vec();
    }
    let mut flat = Vec::new();
    let mut holes = Vec::new();
    for (i, l) in loops.iter().enumerate() {
        if i > 0 {
            holes.push(flat.len() / 2);
        }
        flat.extend(l.iter().flat_map(|p| [p.x, p.y]));
    }
    // It would panic.
    if flat.iter().any(|x| !x.is_finite()) {
        return vec![];
    }
    let idx = earcutr::earcut(&flat, &holes, 2).unwrap_or_default();
    let at = |i: usize| DVec2::new(flat[2 * i], flat[2 * i + 1]);
    idx.chunks_exact(3)
        .map(|t| {
            // Normalise winding to CCW.
            if (at(t[1]) - at(t[0])).perp_dot(at(t[2]) - at(t[0])) < 0.0 {
                [t[0], t[2], t[1]]
            } else {
                [t[0], t[1], t[2]]
            }
        })
        .collect()
}

/// A point strictly inside the polygon (deliberately off any symmetry axis).
pub fn interior_point(loops: &[Vec<DVec2>]) -> Option<DVec2> {
    let pts: Vec<DVec2> = loops.iter().flatten().copied().collect();
    triangulate(loops)
        .into_iter()
        .map(|t| {
            let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
            ((b - a).perp_dot(c - a), a * 0.3137 + b * 0.3391 + c * 0.3472)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

/// Closest parameters (s on `a0→a1`, t on `b0→b1`), unclamped, of two non-parallel segments.
pub fn segment_cross(a0: DVec3, a1: DVec3, b0: DVec3, b1: DVec3) -> Option<(f64, f64)> {
    let (u, v, w) = (a1 - a0, b1 - b0, a0 - b0);
    let (a, b, c) = (u.dot(u), u.dot(v), v.dot(v));
    let den = a * c - b * b;
    if den <= 1e-12 * a * c {
        return None;
    }
    let (d, e) = (u.dot(w), v.dot(w));
    Some(((b * e - c * d) / den, (a * e - b * d) / den))
}
