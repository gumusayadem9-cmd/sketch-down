//! Which parts of lines can be seen from a camera. Everything is exact: along a line, what a
//! triangle covers is one interval, bounded where the line crosses four planes.

use crate::camera::Camera;
use eframe::egui::{Pos2, Rect};
use glam::DVec3;

/// A part of a line, from 0 at its start to 1 at its end.
pub type Span = [f64; 2];

/// Triangles that hide things, sorted into the cells of a grid over the picture.
pub struct Cover<'a> {
    camera: &'a Camera,
    rect: Rect,
    tris: Vec<Walls>,
    cells: Vec<Vec<u32>>,
    /// Number of cells along each side.
    n: usize,
    /// How far things may be apart and still count as touching.
    slack: f64,
    /// For each triangle the last line it was tried on.
    tried: Vec<u32>,
    line: u32,
}

/// Planes as a normal and a distance: three through the viewer and a side each, pointing inward,
/// and the triangle's own, pointing away from the viewer.
struct Walls([(DVec3, f64); 4]);

/// Where a + (b − a) t is not below zero, within 0 to 1.
fn above(a: f64, b: f64) -> Option<Span> {
    match (a >= 0.0, b >= 0.0) {
        (true, true) => Some([0.0, 1.0]),
        (false, false) => None,
        (true, false) => Some([0.0, a / (a - b)]),
        (false, true) => Some([a / (a - b), 1.0]),
    }
}
fn common(a: Span, b: Span) -> Option<Span> {
    let s = [a[0].max(b[0]), a[1].min(b[1])];
    (s[0] < s[1]).then_some(s)
}

impl<'a> Cover<'a> {
    /// `slack` is how exactly the coordinates are known.
    pub fn new(camera: &'a Camera, rect: Rect, tris: impl ExactSizeIterator<Item = [DVec3; 3]>, slack: f64) -> Self {
        let n = ((tris.len() as f64).sqrt() as usize).clamp(8, 160);
        let mut c = Self { camera, rect, tris: vec![], cells: vec![vec![]; n * n], n, slack, tried: vec![], line: 0 };
        for t in tris {
            let Some(w) = c.walls(t) else { continue };
            let on = t.map(|p| camera.project(p, rect));
            let [x, y] = if let [Some(a), Some(b), Some(d)] = on {
                let r = Rect::from_points(&[a, b, d]).expand(0.01);
                if !r.intersects(rect) {
                    continue;
                }
                [c.cell(r.left(), false)..=c.cell(r.right(), false), c.cell(r.top(), true)..=c.cell(r.bottom(), true)]
            } else if on.iter().any(Option::is_some) || t.iter().any(|p| camera.depth(*p) > 0.0) {
                // It reaches behind the viewer, so it may be anywhere.
                [0..=n - 1, 0..=n - 1]
            } else {
                continue;
            };
            let i = c.tris.len() as u32;
            c.tris.push(w);
            for y in y {
                x.clone().for_each(|x| c.cells[y * n + x].push(i));
            }
        }
        c.tried = vec![0; c.tris.len()];
        c
    }
    fn cell(&self, v: f32, down: bool) -> usize {
        let t = if down { (v - self.rect.top()) / self.rect.height() } else { (v - self.rect.left()) / self.rect.width() };
        ((t * self.n as f32).max(0.0) as usize).min(self.n - 1)
    }
    fn walls(&self, t: [DVec3; 3]) -> Option<Walls> {
        let c = self.camera;
        let n = (t[1] - t[0]).cross(t[2] - t[0]).try_normalize()?;
        let toward = if c.parallel() { -c.forward() } else { c.eye - t[0] };
        let d = n.dot(toward);
        // Seen from the side it covers nothing.
        if d.abs() < if c.parallel() { 1e-9 } else { self.slack } {
            return None;
        }
        let n = if d > 0.0 { -n } else { n };
        let mut w = [(n, n.dot(t[0])); 4];
        for i in 0..3 {
            let (a, b, other) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
            let m = if c.parallel() { (b - a).cross(c.forward()) } else { (a - c.eye).cross(b - c.eye) }.try_normalize()?;
            let m = if m.dot(other - a) < 0.0 { -m } else { m };
            w[i] = (m, m.dot(a));
        }
        Some(Walls(w))
    }

    /// What of a line lies within the picture.
    pub fn within(&self, a: DVec3, b: DVec3) -> Option<Span> {
        let (c, r) = (self.camera, self.rect);
        let (f, x, y) = (c.forward(), c.right(), c.up());
        let wide = (r.width() / r.height().max(1.0)) as f64;
        let mut s = [0.0, 1.0];
        // Tangents, or metres in parallel projection.
        let high = if c.parallel() { c.height * 0.5 } else { c.half() };
        if !c.parallel() {
            s = common(s, above(c.depth(a) - 1e-3, c.depth(b) - 1e-3)?)?;
        }
        for (axis, shift, most) in [(x, c.shift.x, high * wide), (y, c.shift.y, high)] {
            for sign in [1.0, -1.0] {
                let at = |p: DVec3| {
                    let v = p - c.eye;
                    let z = if c.parallel() { 1.0 } else { v.dot(f) };
                    most * z - sign * (v.dot(axis) - shift * z)
                };
                s = common(s, above(at(a), at(b))?)?;
            }
        }
        Some(s)
    }

    /// The parts of `within` that nothing is in front of.
    pub fn visible(&mut self, a: DVec3, b: DVec3, within: Span) -> Vec<Span> {
        let at = |t: f64| a.lerp(b, t);
        let Some([p, q]) = self.camera.project_seg(at(within[0]), at(within[1]), self.rect) else { return vec![] };
        self.line += 1;
        let mut hidden = vec![];
        for i in self.near(p, q) {
            if std::mem::replace(&mut self.tried[i as usize], self.line) == self.line {
                continue;
            }
            let w = &self.tris[i as usize].0;
            let mut s = Some(within);
            for (k, (n, d)) in w.iter().enumerate() {
                // What touches a triangle is not behind it; what ends at its side is.
                let by = if k == 3 { -self.slack } else { self.slack * 0.01 };
                s = s.and_then(|s| common(s, above(n.dot(a) - d + by, n.dot(b) - d + by)?));
            }
            hidden.extend(s);
        }
        without(within, hidden)
    }
    /// Triangles in the cells that a segment on the screen passes.
    fn near(&self, p: Pos2, q: Pos2) -> Vec<u32> {
        let (p, q) = if p.y <= q.y { (p, q) } else { (q, p) };
        let band = self.rect.height() / self.n as f32;
        let mut out = vec![];
        for y in self.cell(p.y, true)..=self.cell(q.y, true) {
            let top = self.rect.top() + y as f32 * band;
            let x = |at: f32| if q.y - p.y < 1e-3 { None } else { Some(p.x + (q.x - p.x) * ((at - p.y) / (q.y - p.y)).clamp(0.0, 1.0)) };
            let (a, b) = (x(top).unwrap_or(p.x), x(top + band).unwrap_or(q.x));
            for x in self.cell(a.min(b) - 0.01, false)..=self.cell(a.max(b) + 0.01, false) {
                out.extend(&self.cells[y * self.n + x]);
            }
        }
        out
    }
}

/// What is left of a span without some others.
pub fn without(s: Span, mut holes: Vec<Span>) -> Vec<Span> {
    holes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (mut out, mut from) = (vec![], s[0]);
    for h in holes {
        if h[0] > from + 1e-9 {
            out.push([from, h[0]]);
        }
        from = from.max(h[1]);
    }
    if from < s[1] - 1e-9 {
        out.push([from, s[1]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Projection;
    use eframe::egui::{pos2, vec2};
    use glam::{dvec2, dvec3};

    const RECT: Rect = Rect { min: pos2(0., 0.), max: pos2(900., 600.) };

    /// The 12 triangles and 12 edges of a box.
    fn cuboid(lo: DVec3, hi: DVec3) -> (Vec<[DVec3; 3]>, Vec<[DVec3; 2]>) {
        let c = crate::camera::corners((lo, hi));
        let (mut t, mut e) = (vec![], vec![]);
        for k in 0..3 {
            let (x, y) = (1 << ((k + 1) % 3), 1 << ((k + 2) % 3));
            for s in [0, 1 << k] {
                t.extend([[c[s], c[s + x], c[s + x + y]], [c[s], c[s + x + y], c[s + y]]]);
            }
            e.extend([0, x, y, x + y].map(|s| [c[s], c[s + (1 << k)]]));
        }
        (t, e)
    }
    fn views() -> Vec<Camera> {
        let mut v = vec![];
        for p in [Projection::Perspective, Projection::Parallel, Projection::TwoPoint] {
            for (yaw, pitch) in [(0.4, -0.5), (2.3, 0.3), (-1.2, -1.2)] {
                let mut c = Camera { yaw, pitch, ..Camera::default() };
                c.fit(DVec3::ZERO, dvec3(3., 2., 2.), 1.5);
                c.set_projection(p, dvec3(1.5, 1., 1.));
                v.push(c);
            }
        }
        v
    }
    fn length(s: &[Span]) -> f64 {
        s.iter().map(|s| s[1] - s[0]).sum()
    }

    #[test]
    fn a_box_shows_the_edges_of_the_sides_in_view() {
        let (tris, edges) = cuboid(DVec3::ZERO, dvec3(3., 2., 2.));
        for c in views() {
            let mut cover = Cover::new(&c, RECT, tris.iter().copied(), 1e-6);
            let seen: Vec<f64> = edges
                .iter()
                .map(|[a, b]| {
                    let s = cover.within(*a, *b).unwrap();
                    length(&cover.visible(*a, *b, s)) / (s[1] - s[0])
                })
                .collect();
            let all = seen.iter().filter(|l| **l > 0.999).count();
            let none = seen.iter().filter(|l| **l < 1e-3).count();
            let to = |p: DVec3, n: DVec3| if c.parallel() { -c.forward().dot(n) } else { (c.eye - p).dot(n) };
            let sides = [DVec3::X, DVec3::Y, DVec3::Z].iter().flat_map(|n| [to(DVec3::ZERO, -*n), to(dvec3(3., 2., 2.), *n)]);
            let edges = [4, 7, 9][sides.filter(|d| *d > 0.0).count() - 1];
            assert_eq!((all, none), (edges, 12 - edges), "{c:?} {seen:?}");
        }
    }

    /// Against asking the same with a ray at many points.
    #[test]
    fn agrees_with_rays() {
        let (mut tris, mut edges) = (vec![], vec![]);
        for (lo, hi) in [(dvec3(0., 0., 0.), dvec3(1., 1., 2.)), (dvec3(1.2, 0.3, 0.), dvec3(2., 1.9, 1.)), (dvec3(0.2, 1.3, 0.5), dvec3(3., 1.7, 0.8)), (dvec3(1., 0., 0.), dvec3(1.1, 1., 2.))] {
            let (t, e) = cuboid(lo, hi);
            tris.extend(t);
            edges.extend(e);
        }
        let mut shown = 0;
        for c in views() {
            let mut cover = Cover::new(&c, RECT, tris.iter().copied(), 1e-6);
            for [a, b] in &edges {
                let s = cover.within(*a, *b).unwrap_or([0.0, 0.0]);
                let seen = cover.visible(*a, *b, s);
                for i in 0..23 {
                    let t = (i as f64 + 0.37) / 23.0;
                    let p = a.lerp(*b, t);
                    let Some(q) = c.project(p, RECT).filter(|q| RECT.contains(*q)) else { continue };
                    let (ray, len, _) = c.sight(p);
                    let free = tris.iter().all(|t| ray.triangle(t[0], t[1], t[2]).is_none_or(|h| h > len - 1e-5));
                    let near_end = seen.iter().flatten().any(|e| (e - t).abs() < 2e-3);
                    let inside = seen.iter().any(|s| s[0] < t && t < s[1]);
                    assert!(near_end || inside == free, "{q:?} {t} {seen:?}");
                    shown += inside as u32;
                }
            }
        }
        assert!(shown > 1000);
    }

    #[test]
    fn a_line_across_a_window() {
        // A plate covers the middle third, from above, in front of a long line.
        let plate = cuboid(dvec3(1., -5., 1.), dvec3(2., 5., 1.1)).0;
        let c = Camera { yaw: std::f64::consts::FRAC_PI_2, pitch: -std::f64::consts::FRAC_PI_2, projection: Projection::Parallel, height: 8., eye: dvec3(1.5, 0., 20.), ..Camera::default() };
        let mut cover = Cover::new(&c, RECT, plate.iter().copied(), 1e-6);
        let (a, b) = (dvec3(0., 0., 0.), dvec3(3., 0., 0.));
        let seen = cover.visible(a, b, [0., 1.]);
        assert!(seen.len() == 2 && (length(&seen) - 2. / 3.).abs() < 1e-6, "{seen:?}");
        // Above the plate, and lying on it, it is all there.
        for z in [1.1, 2.] {
            assert_eq!(cover.visible(a + DVec3::Z * z, b + DVec3::Z * z, [0., 1.]), [[0., 1.]]);
        }
        // An endless line ends with the picture, which is 12 m wide.
        let s = cover.within(dvec3(-100., 0., 0.), dvec3(100., 0., 0.)).unwrap();
        assert!(((s[1] - s[0]) * 200. - 12.).abs() < 1e-6);
        assert!(cover.within(dvec3(-100., 30., 0.), dvec3(100., 30., 0.)).is_none());
    }

    #[test]
    fn behind_the_viewer_nothing_is_seen() {
        let c = Camera { eye: DVec3::ZERO, yaw: 0., pitch: 0., shift: dvec2(0., 0.), projection: Projection::Perspective, ..Camera::default() };
        // A floor that passes under the viewer hides what is below it.
        let floor = [[dvec3(-50., -50., -1.), dvec3(50., -50., -1.), dvec3(50., 50., -1.)], [dvec3(-50., -50., -1.), dvec3(50., 50., -1.), dvec3(-50., 50., -1.)]];
        let mut cover = Cover::new(&c, Rect::from_min_size(pos2(0., 0.), vec2(900., 600.)), floor.iter().copied(), 1e-6);
        assert!(cover.within(dvec3(-5., 0., 0.), dvec3(-1., 0., 0.)).is_none());
        let (a, b) = (dvec3(20., -2., -1.5), dvec3(20., 2., -1.5));
        let s = cover.within(a, b).unwrap();
        assert!(cover.visible(a, b, s).is_empty());
        let up = DVec3::Z;
        assert!((length(&cover.visible(a + up, b + up, s)) - (s[1] - s[0])).abs() < 1e-9);
    }
}
