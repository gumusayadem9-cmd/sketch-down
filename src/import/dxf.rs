//! DXF: lines, curves, faces and blocks. Written as pairs of a number that says what
//! follows, and a value, each on its own line.

use super::{MOST_DEFS, MOST_FACES, MOST_VERTS, Progress, Raw, RawDef, RawFace, RawLine, RawMaterial, Trouble};
use crate::look::Rgb;
use glam::{DAffine3, DMat3, DVec3};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// Segments of a full turn.
const ROUND: f64 = 48.0;

/// Something that starts with a 0: an entity, a layer, the edge of a section.
struct Record<'a> {
    kind: &'a str,
    pairs: Vec<(i32, &'a str)>,
}

impl<'a> Record<'a> {
    fn text(&self, code: i32) -> Option<&'a str> {
        self.pairs.iter().find(|p| p.0 == code).map(|p| p.1)
    }
    fn get(&self, code: i32) -> Option<f64> {
        self.text(code)?.parse().ok()
    }
    fn num(&self, code: i32) -> f64 {
        self.get(code).unwrap_or(0.0)
    }
    fn int(&self, code: i32) -> i64 {
        self.text(code).and_then(|t| t.parse().ok()).unwrap_or(0)
    }
    /// The point whose x has this code.
    fn point(&self, code: i32) -> DVec3 {
        DVec3::new(self.num(code), self.num(code + 10), self.num(code + 20))
    }
    fn all(&self, code: i32) -> impl Iterator<Item = f64> + '_ {
        self.pairs.iter().filter(move |p| p.0 == code).map(|p| p.1.parse().unwrap_or(f64::NAN))
    }
    /// The axes in which flat entities are given, derived from their normal alone.
    fn axes(&self) -> DMat3 {
        let n = DVec3::new(self.num(210), self.num(220), self.get(230).unwrap_or(1.0));
        let Some(n) = n.try_normalize() else { return DMat3::IDENTITY };
        let x = if n.x.abs() < 1.0 / 64.0 && n.y.abs() < 1.0 / 64.0 { DVec3::Y.cross(n) } else { DVec3::Z.cross(n) }.normalize();
        DMat3::from_cols(x, n.cross(x), n)
    }
}

/// Text in the encoding the file was written with.
fn decode(b: &[u8]) -> String {
    match std::str::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)) {
        Ok(s) => s.into(),
        Err(_) => {
            let head = String::from_utf8_lossy(&b[..b.len().min(20_000)]).to_ascii_uppercase();
            let turkish = head.contains("ANSI_1254");
            let char = |c: &u8| match c {
                0xD0 if turkish => 'Ğ',
                0xDD if turkish => 'İ',
                0xDE if turkish => 'Ş',
                0xF0 if turkish => 'ğ',
                0xFD if turkish => 'ı',
                0xFE if turkish => 'ş',
                _ => *c as char,
            };
            b.iter().map(char).collect()
        }
    }
}

fn records<'a>(text: &'a str, p: &Progress) -> Result<Vec<Record<'a>>, Trouble> {
    let mut out: Vec<Record> = vec![];
    let mut lines = text.lines().map(str::trim);
    let mut n = 0usize;
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let Ok(code) = code.parse::<i32>() else {
            // One stray line at the end is harmless, at the start it is another kind of file.
            if out.is_empty() {
                return Err(Trouble::Damaged);
            }
            break;
        };
        match (code, out.last_mut()) {
            (0, _) => out.push(Record { kind: value, pairs: vec![] }),
            (999, _) => {}
            (_, Some(r)) => r.pairs.push((code, value)),
            (_, None) => return Err(Trouble::Damaged),
        }
        n += 1;
        if n.is_multiple_of(65536) {
            p.at((value.as_ptr() as usize - text.as_ptr() as usize) / 2, text.len())?;
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct Layer {
    color: i64,
    shown: bool,
}

/// Each block may be an array of a million others.
const MOST_COPIES_READ: usize = 2_000_000;

struct Reader<'a> {
    raw: Raw,
    layers: HashMap<&'a str, Layer>,
    blocks: HashMap<String, usize>,
    colors: HashMap<Rgb, u32>,
    faces: usize,
    verts: usize,
    copies: usize,
}

pub fn read(b: &[u8], p: &Progress) -> Result<Raw, Trouble> {
    if b.starts_with(b"AutoCAD Binary DXF") {
        return Err(Trouble::Damaged);
    }
    let text = decode(b);
    let all = records(&text, p)?;
    if !all.iter().any(|r| r.kind == "SECTION") {
        return Err(Trouble::Damaged);
    }
    let mut r = Reader { raw: Raw::default(), layers: HashMap::new(), blocks: HashMap::new(), colors: HashMap::new(), faces: 0, verts: 0, copies: 0 };
    r.raw.defs.push(RawDef::default());
    // Blocks may use ones that come later.
    for b in all.iter().filter(|r| r.kind == "BLOCK") {
        let Some(name) = b.text(2) else { continue };
        if r.raw.defs.len() >= MOST_DEFS {
            return Err(Trouble::TooLarge);
        }
        r.blocks.insert(name.to_uppercase(), r.raw.defs.len());
        r.raw.defs.push(RawDef { name: name.chars().take(100).collect(), component: true, ..RawDef::default() });
    }
    let mut section = "";
    let mut block: Option<(usize, DVec3)> = None;
    let mut i = 0;
    while i < all.len() {
        let e = &all[i];
        i += 1;
        if i.is_multiple_of(4096) {
            p.at(all.len() + i, all.len() * 2)?;
        }
        match e.kind {
            "SECTION" => {
                section = e.text(2).unwrap_or_default();
                if section == "HEADER" {
                    r.header(e);
                }
            }
            "ENDSEC" => section = "",
            "LAYER" if section == "TABLES" => {
                let color = e.int(62);
                let layer = Layer { color: color.abs(), shown: color >= 0 && e.int(70) & 1 == 0 };
                r.layers.insert(e.text(2).unwrap_or_default(), layer);
            }
            "BLOCK" if section == "BLOCKS" => {
                block = e.text(2).and_then(|n| r.blocks.get(&n.to_uppercase())).map(|d| (*d, e.point(10)));
            }
            "ENDBLK" => block = None,
            _ if section == "ENTITIES" || section == "BLOCKS" => {
                // The corners of a polyline are records of their own.
                let from = i;
                while e.kind == "POLYLINE" && all.get(i).is_some_and(|v| v.kind == "VERTEX") {
                    i += 1;
                }
                let (d, base) = match (section, block) {
                    ("BLOCKS", Some(b)) => b,
                    ("BLOCKS", None) => continue,
                    _ => (0, DVec3::ZERO),
                };
                if e.kind == "SEQEND" || e.int(67) == 1 {
                    continue;
                }
                let layer = e.text(8).and_then(|l| r.layers.get(l)).copied();
                if layer.is_some_and(|l| !l.shown) || e.int(60) == 1 {
                    r.raw.skip("hidden layers");
                    continue;
                }
                r.entity(d, base, e, &all[from..i], layer);
                if r.faces > MOST_FACES || r.verts > MOST_VERTS || r.copies > MOST_COPIES_READ {
                    return Err(Trouble::TooLarge);
                }
            }
            _ => {}
        }
    }
    Ok(r.raw)
}

impl Reader<'_> {
    fn header(&mut self, e: &Record) {
        let units = e.pairs.iter().position(|p| *p == (9, "$INSUNITS"));
        let code = units.and_then(|i| e.pairs.get(i + 1)).and_then(|p| p.1.parse::<i32>().ok());
        self.raw.unit = match code {
            Some(1) => Some(0.0254),
            Some(2) => Some(0.3048),
            Some(4) => Some(0.001),
            Some(5) => Some(0.01),
            Some(6) => Some(1.0),
            Some(7) => Some(1000.0),
            Some(10) => Some(0.9144),
            Some(14) => Some(0.1),
            _ => None,
        };
    }
    fn paint(&mut self, e: &Record, layer: Option<Layer>) -> Option<u32> {
        let rgb = match (e.text(420).and_then(|c| c.parse::<u32>().ok()), e.text(62)) {
            (Some(c), _) => [(c >> 16) as u8, (c >> 8) as u8, c as u8],
            (None, Some(c)) if !matches!(c, "0" | "256") => indexed(c.parse().ok()?)?,
            _ => indexed(layer?.color)?,
        };
        Some(*self.colors.entry(rgb).or_insert_with(|| {
            self.raw.materials.push(RawMaterial { name: String::new(), color: rgb, alpha: 1.0, picture: None });
            self.raw.materials.len() as u32 - 1
        }))
    }
    fn verts(&mut self, d: usize, pts: impl IntoIterator<Item = DVec3>) -> Vec<u32> {
        let v = &mut self.raw.defs[d].verts;
        let n = v.len();
        v.extend(pts);
        self.verts += v.len() - n;
        (n as u32..v.len() as u32).collect()
    }
    fn face(&mut self, d: usize, pts: impl IntoIterator<Item = DVec3>, material: Option<u32>) {
        let l = self.verts(d, pts);
        self.faces += 1;
        self.raw.defs[d].faces.push(RawFace { loops: vec![l], material, uv: vec![] });
    }
    fn line(&mut self, d: usize, pts: Vec<DVec3>, curve: bool) {
        if pts.len() > 1 {
            let points = self.verts(d, pts);
            self.raw.defs[d].lines.push(RawLine { points, curve });
        }
    }
    /// Corners joined by straight lines and arcs; the number of a corner is the bulge towards the next.
    fn polyline(&mut self, d: usize, pts: &[(DVec3, f64)], closed: bool, xf: impl Fn(DVec3) -> DVec3) {
        let mut straight: Vec<DVec3> = vec![];
        let n = pts.len();
        for i in 0..if closed { n } else { n.saturating_sub(1) } {
            let ((a, bulge), (b, _)) = (pts[i], pts[(i + 1) % n]);
            let arc = if bulge.abs() > 1e-6 { bulged(a, b, bulge) } else { vec![] };
            if straight.is_empty() {
                straight.push(xf(a));
            }
            if arc.is_empty() {
                straight.push(xf(b));
            } else {
                self.line(d, std::mem::take(&mut straight), false);
                self.line(d, arc.into_iter().map(&xf).collect(), true);
            }
        }
        self.line(d, straight, false);
    }

    fn entity(&mut self, d: usize, base: DVec3, e: &Record, corners: &[Record], layer: Option<Layer>) {
        let axes = e.axes();
        // Flat entities have coordinates in their own axes, others in the drawing's.
        let flat = |p: DVec3| axes * p - base;
        match e.kind {
            "LINE" => self.line(d, vec![e.point(10) - base, e.point(11) - base], false),
            "3DFACE" => {
                let mut p: Vec<DVec3> = [10, 11, 12, 13].map(|c| e.point(c) - base).to_vec();
                if e.text(13).is_none() || p[2] == p[3] {
                    p.pop();
                }
                let m = self.paint(e, layer);
                self.face(d, p, m);
            }
            "SOLID" | "TRACE" => {
                // The corners go in a zigzag.
                let mut p: Vec<DVec3> = [10, 11, 13, 12].map(|c| flat(e.point(c))).to_vec();
                if e.text(13).is_none() || p[2] == p[3] {
                    p.remove(2);
                }
                let m = self.paint(e, layer);
                self.face(d, p, m);
            }
            "LWPOLYLINE" => {
                let z = e.num(38);
                let mut pts: Vec<(DVec3, f64)> = vec![];
                for (code, v) in &e.pairs {
                    let v = || v.parse().unwrap_or(f64::NAN);
                    match (code, pts.last_mut()) {
                        (10, _) => pts.push((DVec3::new(v(), 0.0, z), 0.0)),
                        (20, Some(p)) => p.0.y = v(),
                        (42, Some(p)) => p.1 = v(),
                        _ => {}
                    }
                }
                self.polyline(d, &pts, e.int(70) & 1 == 1, flat);
            }
            "POLYLINE" => self.old_polyline(d, base, e, corners, layer),
            "CIRCLE" | "ARC" => {
                let (c, r) = (e.point(10), e.num(40));
                let (from, turn) = if e.kind == "ARC" {
                    let from = e.num(50).to_radians();
                    let turn = (e.num(51).to_radians() - from).rem_euclid(TAU);
                    (from, if turn < 1e-9 { TAU } else { turn })
                } else {
                    (0.0, TAU)
                };
                if r > 0.0 && from.is_finite() && turn.is_finite() {
                    self.line(d, sweep(from, turn).map(|a| flat(c + DVec3::new(a.cos(), a.sin(), 0.0) * r)).collect(), true);
                }
            }
            "ELLIPSE" => {
                let (c, x) = (e.point(10), e.point(11));
                let y = axes.z_axis.cross(x) * e.num(40);
                let from = e.num(41);
                let to = e.get(42).unwrap_or(TAU);
                let turn = (to - from).rem_euclid(TAU);
                if from.is_finite() && turn.is_finite() {
                    let turn = if turn < 1e-9 { TAU } else { turn };
                    self.line(d, sweep(from, turn).map(|a| c + x * a.cos() + y * a.sin() - base).collect(), true);
                }
            }
            "SPLINE" => match spline(e) {
                Some(pts) => self.line(d, pts.into_iter().map(|p| p - base).collect(), true),
                None => self.raw.skip("SPLINE"),
            },
            "INSERT" => {
                let Some(&to) = e.text(2).and_then(|n| self.blocks.get(&n.to_uppercase())) else {
                    self.raw.skip("missing blocks");
                    return;
                };
                let scale = DVec3::new(e.get(41).unwrap_or(1.0), e.get(42).unwrap_or(1.0), e.get(43).unwrap_or(1.0));
                let turn = DMat3::from_rotation_z(e.num(50).to_radians());
                let (cols, rows) = (e.int(70).clamp(1, 1000), e.int(71).clamp(1, 1000));
                for k in 0..cols * rows {
                    let step = turn * DVec3::new((k % cols) as f64 * e.num(44), (k / cols) as f64 * e.num(45), 0.0);
                    let xf = DAffine3 { matrix3: axes * turn * DMat3::from_diagonal(scale), translation: axes * (e.point(10) + step) - base };
                    self.raw.defs[d].insts.push((to, xf));
                    self.copies += 1;
                }
            }
            // Belong to an entity before them, or show nothing.
            "VERTEX" | "ATTRIB" | "POINT" | "VIEWPORT" => {}
            other => self.raw.skip(other),
        }
    }

    fn old_polyline(&mut self, d: usize, base: DVec3, e: &Record, corners: &[Record], layer: Option<Layer>) {
        let flags = e.int(70);
        let at = |v: &Record| v.point(10);
        if flags & 64 != 0 {
            // Points first, then faces that refer to them by number, negative beside an edge that is not drawn.
            let pts: Vec<DVec3> = corners.iter().filter(|v| v.int(70) & 64 != 0).map(|v| at(v) - base).collect();
            let ids = self.verts(d, pts);
            let m = self.paint(e, layer);
            for v in corners.iter().filter(|v| v.int(70) & 192 == 128) {
                let l: Vec<u32> = (71..75).filter_map(|c| ids.get((v.int(c).unsigned_abs() as usize).checked_sub(1)?)).copied().collect();
                if l.len() > 2 {
                    self.faces += 1;
                    self.raw.defs[d].faces.push(RawFace { loops: vec![l], material: m, uv: vec![] });
                }
            }
        } else if flags & 16 != 0 {
            // A grid of points.
            let pts: Vec<DVec3> = corners.iter().filter(|v| v.int(70) & 64 != 0).map(|v| at(v) - base).collect();
            let (m, n) = (e.int(71).clamp(0, 1 << 20) as usize, e.int(72).clamp(0, 1 << 20) as usize);
            if m * n != pts.len() || m < 2 || n < 2 {
                self.raw.skip("POLYLINE");
                return;
            }
            let ids = self.verts(d, pts);
            let paint = self.paint(e, layer);
            for i in 0..if flags & 1 != 0 { m } else { m - 1 } {
                for j in 0..if flags & 32 != 0 { n } else { n - 1 } {
                    let at = |i: usize, j: usize| ids[i % m * n + j % n];
                    let l = vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                    self.faces += 1;
                    self.raw.defs[d].faces.push(RawFace { loops: vec![l], material: paint, uv: vec![] });
                }
            }
        } else {
            // Points of a spline's frame are not on it.
            let pts: Vec<(DVec3, f64)> = corners.iter().filter(|v| v.int(70) & 16 == 0).map(|v| (at(v), v.num(42))).collect();
            let axes = e.axes();
            let in_space = flags & 8 != 0;
            self.polyline(d, &pts, flags & 1 == 1, |p| if in_space { p - base } else { axes * p - base });
        }
    }
}

/// Angles along an arc, both ends included.
fn sweep(from: f64, turn: f64) -> impl Iterator<Item = f64> {
    let n = (turn.abs() / TAU * ROUND).ceil().clamp(2.0, ROUND) as usize;
    (0..=n).map(move |i| from + turn * i as f64 / n as f64)
}

/// The arc between two corners whose bulge is the tangent of a quarter of its angle.
fn bulged(a: DVec3, b: DVec3, bulge: f64) -> Vec<DVec3> {
    let chord = b - a;
    let turn = 4.0 * bulge.atan();
    let c = (a + b) * 0.5 + DVec3::new(-chord.y, chord.x, 0.0) * ((1.0 - bulge * bulge) / (4.0 * bulge));
    let r = a - c;
    if !c.is_finite() || chord.length() < 1e-12 {
        return vec![];
    }
    let mut p: Vec<DVec3> = sweep(0.0, turn).map(|t| c + DMat3::from_rotation_z(t) * r).collect();
    if let Some(last) = p.last_mut() {
        *last = b;
    }
    p
}

/// Points along a B-spline, or the points it was fitted through when it has nothing else.
fn spline(e: &Record) -> Option<Vec<DVec3>> {
    let points = |code: i32| -> Vec<DVec3> {
        let axis = |k: i32| e.all(code + 10 * k).collect::<Vec<f64>>();
        let (x, y, z) = (axis(0), axis(1), axis(2));
        (0..x.len().min(y.len())).map(|i| DVec3::new(x[i], y[i], z.get(i).copied().unwrap_or(0.0))).collect()
    };
    let (p, knots, weights): (_, Vec<f64>, Vec<f64>) = (points(10), e.all(40).collect(), e.all(41).collect());
    let k = e.int(71).clamp(1, 20) as usize;
    if p.len() <= k || knots.len() != p.len() + k + 1 || knots.windows(2).any(|w| w[0] > w[1] || !w[1].is_finite()) {
        let fit = points(11);
        return (fit.len() > 1).then(|| smooth(&fit));
    }
    let weight = |i: usize| if weights.len() == p.len() { weights[i] } else { 1.0 };
    let (from, to) = (knots[k], knots[p.len()]);
    let n = ((p.len() - k) * 8).clamp(8, 2000);
    let at = |t: f64| {
        let s = (k..p.len()).rfind(|&i| knots[i] <= t && knots[i] < knots[i + 1]).unwrap_or(k);
        // De Boor's scheme, with the weight as a fourth coordinate.
        let mut d: Vec<glam::DVec4> = (s - k..=s).map(|i| (p[i] * weight(i)).extend(weight(i))).collect();
        for r in 1..=k {
            for j in (r..=k).rev() {
                let i = j + s - k;
                let span = knots[i + k + 1 - r] - knots[i];
                let a = if span > 0.0 { (t - knots[i]) / span } else { 0.0 };
                d[j] = d[j - 1] * (1.0 - a) + d[j] * a;
            }
        }
        d[k].truncate() / d[k].w
    };
    Some((0..=n).map(|i| at(from + (to - from) * i as f64 / n as f64)).collect())
}

/// A smooth curve through points.
fn smooth(p: &[DVec3]) -> Vec<DVec3> {
    let mut out = vec![p[0]];
    for i in 0..p.len() - 1 {
        let (a, b) = (p[i], p[i + 1]);
        let (from, to) = ((b - p[i.saturating_sub(1)]) * 0.5, (p[(i + 2).min(p.len() - 1)] - a) * 0.5);
        out.extend((1..=8).map(|k| {
            let t = k as f64 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            a * (2.0 * t3 - 3.0 * t2 + 1.0) + from * (t3 - 2.0 * t2 + t) + b * (3.0 * t2 - 2.0 * t3) + to * (t3 - t2)
        }));
    }
    out
}

/// AutoCAD's numbered colours. 7 is the one of plain paper, so it says nothing.
fn indexed(c: i64) -> Option<Rgb> {
    Some(match c {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        8 => [128, 128, 128],
        9 => [192, 192, 192],
        10..=249 => {
            // Hues in steps of 15 degrees, each in five shades, pure and pale.
            let hue = (c / 10 - 1) as f64 * 0.25;
            let v = [1.0, 0.74, 0.5, 0.4, 0.3][(c % 10 / 2) as usize];
            let s = if c % 2 == 0 { 1.0 } else { 0.5 };
            let f = |shift: f64| {
                let x = ((hue + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
                ((1.0 - s + s * x.clamp(0.0, 1.0)) * v * 255.0).round() as u8
            };
            [f(0.0), f(4.0), f(2.0)]
        }
        250..=255 => [[51, 80, 105, 130, 190, 255][(c - 250) as usize]; 3],
        _ => return None,
    })
}
