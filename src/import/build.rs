//! Makes a document of what a file contained: the steps are welding, dropping what is
//! degenerate or there twice, turning faces outward, joining coplanar ones, and finding
//! the edges that need not be drawn.

use super::{Progress, Raw, RawDef, RawMaterial, Trouble, Up, sound};
use crate::doc::{Doc, NewDef};
use crate::geom::{Basis, EPS, inside, newell, triangulate};
use crate::material::{self, Material, Materials, Paint, Paints, Picture, Texture, Uv};
use crate::model::{Model, NewEdge, NewFace};
use glam::{DAffine3, DMat3, DVec2, DVec3};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Options {
    /// Metres per unit of the file.
    pub unit: f64,
    pub up: Up,
    /// Join coplanar faces that share an edge.
    pub merge: bool,
    /// Do not draw edges between faces that meet at a small angle.
    pub soften: bool,
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Report {
    pub groups: usize,
    pub faces: usize,
    pub edges: usize,
    /// Triangles or polygons that went into other faces.
    pub joined: usize,
    /// Faces without an area, or that were there twice.
    pub dropped: usize,
    pub turned: usize,
    /// Parts whose faces enclose a volume.
    pub closed: usize,
    /// Moved to the origin from this far away, in metres.
    pub moved: Option<f64>,
    pub pictures_refused: usize,
}

/// Cosine of the angle below which an edge may be softened.
const SMOOTH: f64 = 0.866;
/// Further out than this, positions would jitter on the screen.
const FAR: f64 = 20_000.0;

type Sides = HashMap<(u32, u32), [Option<u32>; 2]>;

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}
fn sides(l: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
}

pub fn build(mut raw: Raw, o: &Options, p: &Progress) -> Result<(Doc, Report), Trouble> {
    let mut report = Report::default();
    let (lo, hi) = raw.extent()?;
    let turn = match o.up {
        Up::Z => DMat3::IDENTITY,
        Up::Y => DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y),
        Up::X => DMat3::from_cols(DVec3::Z, DVec3::X, DVec3::Y),
    };
    let centre = turn * (lo + hi) * 0.5 * o.unit;
    let shift = if centre.length() > FAR { -centre.round() } else { DVec3::ZERO };
    if shift != DVec3::ZERO {
        report.moved = Some(shift.length());
    }

    // Programs with our axes write one node that turns everything for the format. Undone
    // there, the parts inside keep their own axes.
    let mut turn = turn;
    let scene = &mut raw.defs[0];
    if let [(_, xf)] = &mut scene.insts[..]
        && scene.faces.is_empty()
        && scene.lines.is_empty()
        && (turn * xf.matrix3).abs_diff_eq(DMat3::IDENTITY, 1e-6)
    {
        *xf = DAffine3::from_translation(turn * xf.translation);
        turn = DMat3::IDENTITY;
    }

    let (paints, materials, sizes) = paints(std::mem::take(&mut raw.materials), &raw, o.unit, p, &mut report)?;
    let scale = sizes.iter().filter_map(|(i, s)| Some((paints[*i as usize]?.id()?, *s))).collect();
    let total = raw.face_count().max(1);
    let mut done = 0;
    let mut parts = vec![];
    let known = raw.edges_known;
    for (i, d) in raw.defs.into_iter().enumerate() {
        let shift = if i == 0 { shift } else { DVec3::ZERO };
        let insts = d.insts.iter().map(|(c, xf)| {
            // The same placement, between axes turned and lengths scaled.
            let at = DAffine3 { matrix3: turn * xf.matrix3 * turn.transpose(), translation: turn * xf.translation * o.unit + shift };
            (*c, at)
        });
        let (insts, name, component) = (insts.collect(), d.name.clone(), d.component);
        let size = d.faces.len();
        let w = Work { o, known, paints: &paints, sizes: &sizes, scale: &scale, p, done, total };
        let model = w.part(d, turn * o.unit, shift, &mut report)?;
        done += size;
        report.faces += model.faces().count();
        report.edges += model.edges().count();
        parts.push(NewDef { name, component, model, insts });
    }
    report.groups = parts.iter().filter(|p| !p.model.is_empty() || !p.insts.is_empty()).count().saturating_sub(1);
    // A scene that only holds one thing at its own place is that thing.
    while let [(only, xf)] = parts[0].insts[..]
        && parts[0].model.is_empty()
        && xf.abs_diff_eq(DAffine3::IDENTITY, 1e-9)
        && !parts.iter().any(|p| p.insts.iter().any(|i| i.0 == only) && !std::ptr::eq(p, &parts[0]))
    {
        let inner = std::mem::replace(&mut parts[only], NewDef { name: String::new(), component: false, model: Model::default(), insts: vec![] });
        parts[0] = inner;
        report.groups = report.groups.saturating_sub(1);
    }
    let doc = Doc::assemble(parts, materials);
    if report.faces + report.edges == 0 {
        return Err(Trouble::Empty);
    }
    Ok((doc, report))
}

type Found = (Vec<Option<Paint>>, Materials, HashMap<u32, DVec2>);

fn paints(list: Vec<RawMaterial>, raw: &Raw, unit: f64, p: &Progress, report: &mut Report) -> Result<Found, Trouble> {
    // How large one copy of a picture is on the first face that shows it.
    let mut sizes: HashMap<u32, DVec2> = HashMap::new();
    for d in &raw.defs {
        for f in &d.faces {
            if let Some(m) = f.material.filter(|m| !sizes.contains_key(m) && !f.uv.is_empty())
                && let Some(uv) = lay(&d.verts, &f.loops[0], &f.uv, DVec2::ONE)
            {
                let of = |r: [f64; 4]| (unit / DVec3::new(r[0], r[1], r[2]).length()).clamp(1e-3, 1e5);
                sizes.insert(m, DVec2::new(of(uv.u), of(uv.v)));
            }
        }
    }
    let mut all = Materials::default();
    let mut out = vec![];
    let n = list.len();
    for (i, m) in list.into_iter().enumerate() {
        p.at(i, n)?;
        let alpha = if m.alpha.is_finite() { (m.alpha.clamp(0.0, 1.0) * 255.0).round() as u8 } else { 255 };
        let picture = m.picture.and_then(|(name, b)| match Picture::new(&name, b) {
            Ok(p) => Some(p),
            Err(_) => {
                report.pictures_refused += 1;
                None
            }
        });
        // What programs write for faces without a material, ours included.
        let bare = alpha == 255 && picture.is_none() && matches!(&m.name[..], "Default" | "default" | "FrontColor" | "Default_Material");
        if bare {
            out.push(None);
            continue;
        }
        if alpha == 255 && picture.is_none() && (m.name.trim().is_empty() || m.name.starts_with('#')) {
            out.push(Some(m.color.into()));
            continue;
        }
        let stem: String = m.name.chars().filter(|c| !c.is_control()).take(100).collect();
        let mut new = Material::new(all.free_name(if stem.trim().is_empty() { "Malzeme" } else { stem.trim() }), m.color);
        new.alpha = alpha.max(1);
        if let Some(pic) = picture {
            let pic = Arc::new(pic);
            new.color = pic.average;
            let mut t = Texture::new(pic, 1.0);
            match sizes.get(&(i as u32)) {
                Some(s) => t.size = s.to_array(),
                None => _ = sizes.insert(i as u32, DVec2::from(t.size)),
            }
            new.texture = Some(t);
        } else {
            sizes.remove(&(i as u32));
        }
        out.push(Some(Paint::of(new.id)));
        all.add(Arc::new(new));
    }
    Ok((out, all, sizes))
}

/// How a picture of the given size lies on a polygon, from its place at each corner.
fn lay(verts: &[DVec3], l: &[u32], uv: &[DVec2], size: DVec2) -> Option<Uv> {
    let at = |i: usize| verts.get(l[i] as usize).copied().filter(|p| sound(*p));
    let a = at(0)?;
    let far = |f: &dyn Fn(DVec3) -> f64| (1..l.len()).filter_map(|i| Some((i, f(at(i)?)))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|x| x.0);
    let j = far(&|p| p.distance_squared(a))?;
    let along = (at(j)? - a).try_normalize()?;
    let k = far(&|p| (p - a).cross(along).length_squared())?;
    Uv::through([a, at(j)?, at(k)?], [uv[0] * size, uv[j] * size, uv[k] * size])
}

#[derive(Clone)]
struct Part {
    loops: Vec<Vec<u32>>,
    n: DVec3,
    color: Paints,
}

struct Work<'a> {
    o: &'a Options,
    known: bool,
    paints: &'a [Option<Paint>],
    sizes: &'a HashMap<u32, DVec2>,
    /// The same by the material's own number.
    scale: &'a HashMap<material::Id, DVec2>,
    p: &'a Progress,
    done: usize,
    total: usize,
}

impl Work<'_> {
    fn tick(&self, i: usize) -> Result<(), Trouble> {
        if i.is_multiple_of(8192) { self.p.at(self.done + i, self.total) } else { Ok(()) }
    }

    fn part(&self, d: RawDef, turn: DMat3, shift: DVec3, report: &mut Report) -> Result<Model, Trouble> {
        let placed: Vec<DVec3> = d.verts.iter().map(|p| turn * *p + shift).collect();
        let good = || placed.iter().copied().filter(|p| sound(*p));
        let Some(size) = good().reduce(DVec3::min).zip(good().reduce(DVec3::max)).map(|(l, h)| l.distance(h)) else { return Ok(Model::default()) };
        // The kernel takes closer points for one and the same.
        let tol = (size * 1e-7).max(EPS * 1.5);
        let (verts, ids) = weld(&placed, tol);
        let id = |v: &u32| ids.get(*v as usize).copied().flatten();

        let mut faces: Vec<Part> = vec![];
        let mut seen: HashMap<Vec<u32>, usize> = HashMap::new();
        for (i, f) in d.faces.iter().enumerate() {
            self.tick(i)?;
            let color = f.material.and_then(|m| self.paints.get(m as usize).copied().flatten());
            let size = f.material.and_then(|m| self.sizes.get(&m));
            let uv = size.filter(|_| f.uv.len() == f.loops[0].len()).and_then(|s| lay(&placed, &f.loops[0], &f.uv, *s));
            let color = match uv {
                Some(uv) => color.map(|c| c.placed(uv)),
                None => color,
            };
            let loops: Option<Vec<Vec<u32>>> = f.loops.iter().map(|l| l.iter().map(id).collect()).collect();
            let mut made = loops.map_or(vec![], |l| shapes(l, &verts, tol));
            if made.is_empty() {
                report.dropped += 1;
            }
            for (loops, n) in made.drain(..) {
                let mut key: Vec<u32> = loops.iter().flatten().copied().collect();
                key.sort_unstable();
                match seen.get(&key) {
                    Some(&k) => {
                        // Written once more: the other way round for the back, or by mistake.
                        let old = &mut faces[k];
                        if n.dot(old.n) < 0.0 {
                            old.color.back = color;
                        } else {
                            old.color = old.color.or(color);
                        }
                        report.dropped += 1;
                    }
                    None => {
                        seen.insert(key, faces.len());
                        faces.push(Part { loops, n, color: color.into() });
                    }
                }
            }
        }
        drop(seen);

        // Edges the file lists, and which curve they belong to.
        let mut lines: HashMap<(u32, u32), u32> = HashMap::new();
        let mut curves = 0;
        for l in &d.lines {
            curves += l.curve as u32;
            let pts: Vec<u32> = l.points.iter().filter_map(id).collect();
            for w in pts.windows(2).filter(|w| w[0] != w[1]) {
                lines.entry(key(w[0], w[1])).or_insert(if l.curve { curves } else { 0 });
            }
        }

        orient(&mut faces, &verts, report);
        let mut faces = if self.o.merge { self.merge(faces, &verts, tol, &lines, report)? } else { faces };
        let straight = if self.o.merge { straighten(&mut faces, &verts, &lines, tol) } else { HashMap::new() };
        for (old, new) in straight {
            // A listed edge that was one of two halves.
            if let Some(c) = lines.remove(&old) {
                lines.entry(new).or_insert(c);
            }
        }

        let at = adjacency(&faces);
        let mut edges = vec![];
        let listed = at.keys().any(|k| lines.contains_key(k));
        for (k, (near, count)) in &at {
            let line = lines.remove(k);
            let smooth = || match near {
                [Some(a), Some(b)] if *count == 2 => {
                    let c = faces[*a as usize].n.dot(faces[*b as usize].n);
                    c > SMOOTH && c < 1.0 - 1e-7
                }
                _ => false,
            };
            let unlisted = line.is_none() && (listed || self.known);
            edges.push(NewEdge { ends: [k.0, k.1], soft: unlisted || self.o.soften && !self.known && smooth(), curve: line.unwrap_or(0) });
        }
        edges.extend(lines.into_iter().map(|(k, c)| NewEdge { ends: [k.0, k.1], soft: false, curve: c }));
        // The order of a hash map would make each import a little different.
        edges.sort_by_key(|e| e.ends);
        let faces = faces.into_iter().map(|f| NewFace { loops: f.loops, n: f.n, color: f.color }).collect();
        Model::assemble(verts, edges, faces).map_err(|_| Trouble::Damaged)
    }

    /// Joins coplanar faces that share an edge and look the same.
    fn merge(&self, faces: Vec<Part>, verts: &[DVec3], tol: f64, lines: &HashMap<(u32, u32), u32>, report: &mut Report) -> Result<Vec<Part>, Trouble> {
        let at: Sides = adjacency(&faces).into_iter().filter(|(_, (_, n))| *n == 2).map(|(k, (s, _))| (k, s)).collect();
        let area = |f: &Part| newell_of(&f.loops[0], verts).length();
        let mut order: Vec<(f64, u32)> = faces.iter().enumerate().map(|(i, f)| (area(f), i as u32)).collect();
        // The largest one knows its plane best.
        order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut taken = vec![false; faces.len()];
        let mut out = vec![];
        for (i, (_, seed)) in order.into_iter().enumerate() {
            self.tick(i)?;
            if std::mem::replace(&mut taken[seed as usize], true) {
                continue;
            }
            let s = &faces[seed as usize];
            let o = verts[s.loops[0][0] as usize];
            let mut region = vec![seed];
            let mut next = 0;
            while let Some(&f) = region.get(next) {
                next += 1;
                for (a, b) in faces[f as usize].loops.iter().flat_map(|l| sides(l)) {
                    let k = key(a, b);
                    let Some(near) = at.get(&k).filter(|_| !lines.contains_key(&k)) else { continue };
                    for g in near.iter().flatten().copied() {
                        let t = &faces[g as usize];
                        let flat = || t.loops.iter().flatten().all(|v| (verts[*v as usize] - o).dot(s.n).abs() < tol);
                        if !taken[g as usize] && t.n.dot(s.n) > 0.999_998 && flat() && self.alike(s, t, verts) {
                            taken[g as usize] = true;
                            region.push(g);
                        }
                    }
                }
            }
            if region.len() == 1 {
                out.push(s.clone());
                continue;
            }
            match outline(&region, &faces, verts, s) {
                Some(l) => {
                    report.joined += region.len() - l.len();
                    out.extend(l);
                }
                None => out.extend(region.iter().map(|f| faces[*f as usize].clone())),
            }
        }
        Ok(out)
    }
    /// The same paint, with the picture running on from one to the other.
    fn alike(&self, a: &Part, b: &Part, verts: &[DVec3]) -> bool {
        let side = |x: Option<Paint>, y: Option<Paint>| self.alike_on(x, y, b, verts);
        side(a.color.front, b.color.front) && side(a.color.back, b.color.back)
    }
    fn alike_on(&self, x: Option<Paint>, y: Option<Paint>, b: &Part, verts: &[DVec3]) -> bool {
        let (Some(x), Some(y)) = (x, y) else { return x == y };
        if x.bare() != y.bare() {
            return false;
        }
        let (Some(u), Some(v)) = (x.uv(), y.uv()) else { return x.uv() == y.uv() };
        let Some(size) = x.id().and_then(|i| self.scale.get(&i)) else { return true };
        // Shifted by whole copies it looks the same; but the shift must be one for all corners.
        let off = |p: &u32| (u.at(verts[*p as usize]) - v.at(verts[*p as usize])) / *size;
        let first = off(&b.loops[0][0]).round();
        b.loops[0].iter().all(|p| (off(p) - first).abs().max_element() < 2e-3)
    }
}

/// Points closer than `tol` become one. Gives the kept points, and for each old one its new number.
fn weld(pts: &[DVec3], tol: f64) -> (Vec<DVec3>, Vec<Option<u32>>) {
    let cell = |p: DVec3| (p / (tol * 4.0)).floor().as_i64vec3();
    let mut grid: HashMap<glam::I64Vec3, Vec<u32>> = HashMap::new();
    let mut out: Vec<DVec3> = vec![];
    let ids = pts.iter().map(|&p| {
        if !sound(p) {
            return None;
        }
        let (lo, hi) = (cell(p - tol), cell(p + tol));
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let near = grid.get(&glam::I64Vec3::new(x, y, z)).into_iter().flatten();
                    if let Some(&i) = near.into_iter().find(|&&i| out[i as usize].distance_squared(p) < tol * tol) {
                        return Some(i);
                    }
                }
            }
        }
        out.push(p);
        grid.entry(cell(p)).or_default().push(out.len() as u32 - 1);
        Some(out.len() as u32 - 1)
    });
    let ids = ids.collect();
    (out, ids)
}

fn newell_of(l: &[u32], verts: &[DVec3]) -> DVec3 {
    newell(&l.iter().map(|v| verts[*v as usize]).collect::<Vec<_>>())
}

/// Removes corners that are there twice in a row and spikes that lead out and back.
fn clean(l: &mut Vec<u32>) {
    loop {
        let n = l.len();
        if n < 3 {
            l.clear();
            return;
        }
        let Some(i) = (0..n).find(|&i| l[i] == l[(i + 1) % n] || l[i] == l[(i + 2) % n]) else { return };
        // Of a spike a-b-a, b and one a go.
        if l[i] != l[(i + 1) % n] {
            l.remove((i + 1) % n);
            let i = if (i + 1) % n < i { i - 1 } else { i };
            l.remove(i);
        } else {
            l.remove(i);
        }
    }
}

/// Faces the kernel can take, out of one polygon of a file: none if it has no area,
/// several if it is not flat or touches itself.
fn shapes(mut loops: Vec<Vec<u32>>, verts: &[DVec3], tol: f64) -> Vec<(Vec<Vec<u32>>, DVec3)> {
    loops.iter_mut().for_each(clean);
    if loops.first().is_none_or(Vec::is_empty) {
        return vec![];
    }
    loops.retain(|l| !l.is_empty());
    let whole = |l: &[u32]| {
        let n = newell_of(l, verts);
        let longest = sides(l).map(|(a, b)| verts[a as usize].distance(verts[b as usize])).fold(0.0, f64::max);
        // Thinner than points can be told apart.
        n.try_normalize().filter(|_| n.length() > tol * longest)
    };
    let Some(n) = whole(&loops[0]) else { return vec![] };
    let o = verts[loops[0][0] as usize];
    let all: Vec<u32> = loops.iter().flatten().copied().collect();
    let flat = all.iter().all(|v| (verts[*v as usize] - o).dot(n).abs() < tol);
    let mut once = HashSet::new();
    if flat && all.iter().all(|v| once.insert(*v)) {
        for l in &mut loops[1..] {
            if newell_of(l, verts).dot(n) > 0.0 {
                l.reverse();
            }
        }
        return vec![(loops, n)];
    }
    let b = Basis::new(o, n);
    let flat: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|v| b.to2(verts[*v as usize])).collect()).collect();
    let parts = triangulate(&flat).into_iter().map(|t| t.map(|i| all[i]).to_vec());
    parts.filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).filter_map(|t| Some((whole(&t)?, t))).map(|(n, t)| (vec![t], n)).collect()
}

/// For each side the first two faces at it, and how many there are.
fn adjacency(faces: &[Part]) -> HashMap<(u32, u32), ([Option<u32>; 2], u32)> {
    let mut at: HashMap<(u32, u32), ([Option<u32>; 2], u32)> = HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        for (a, b) in f.loops.iter().flat_map(|l| sides(l)) {
            let e = at.entry(key(a, b)).or_default();
            if let Some(free) = e.0.iter_mut().find(|x| x.is_none()) {
                *free = Some(i as u32);
            }
            e.1 += 1;
        }
    }
    at
}

/// Makes neighbours agree on which side is the front, and closed parts show it outside.
fn orient(faces: &mut [Part], verts: &[DVec3], report: &mut Report) {
    let at = adjacency(faces);
    let runs = |f: &Part, a: u32, b: u32| f.loops.iter().flat_map(|l| sides(l)).any(|s| s == (a, b));
    let mut flip: Vec<Option<bool>> = vec![None; faces.len()];
    for start in 0..faces.len() {
        if flip[start].is_some() {
            continue;
        }
        flip[start] = Some(false);
        let mut todo = VecDeque::from([start]);
        let mut shell = vec![];
        let (mut closed, mut volume) = (true, 0.0);
        while let Some(i) = todo.pop_front() {
            shell.push(i);
            let turned = flip[i] == Some(true);
            for (a, b) in faces[i].loops.iter().flat_map(|l| sides(l)) {
                let (near, n) = &at[&key(a, b)];
                let [Some(x), Some(y)] = near else {
                    closed = false;
                    continue;
                };
                if *n != 2 {
                    closed = false;
                    continue;
                }
                let j = if *x as usize == i { *y } else { *x } as usize;
                if flip[j].is_none() {
                    // Two neighbours that agree run along their edge in opposite directions.
                    flip[j] = Some(turned ^ runs(&faces[j], a, b));
                    todo.push_back(j);
                }
            }
        }
        let o = verts[faces[start].loops[0][0] as usize];
        for &i in &shell {
            let f = &faces[i];
            let v: f64 = f.loops.iter().map(|l| newell_of(l, verts)).sum::<DVec3>().dot(verts[f.loops[0][0] as usize] - o);
            volume += if flip[i] == Some(true) { -v } else { v };
        }
        let most = shell.iter().filter(|i| flip[**i] == Some(true)).count() * 2 > shell.len();
        if if closed { volume < 0.0 } else { most } {
            shell.iter().for_each(|&i| flip[i] = flip[i].map(|f| !f));
        }
        report.closed += (closed && shell.len() > 3) as usize;
    }
    for (f, _) in faces.iter_mut().zip(flip).filter(|(_, t)| *t == Some(true)) {
        f.loops.iter_mut().for_each(|l| l.reverse());
        f.n = -f.n;
        f.color = f.color.turned();
        report.turned += 1;
    }
}

/// The faces a region of joined ones makes, or nothing if its contours are not clear.
fn outline(region: &[u32], faces: &[Part], verts: &[DVec3], like: &Part) -> Option<Vec<Part>> {
    let all = || region.iter().flat_map(|f| &faces[*f as usize].loops).flat_map(|l| sides(l));
    let inner: HashSet<(u32, u32)> = all().collect();
    let mut from: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut order = vec![];
    for (a, b) in all().filter(|(a, b)| !inner.contains(&(*b, *a))) {
        from.entry(a).or_default().push(b);
        order.push(a);
    }
    let (mut outer, mut holes) = (vec![], vec![]);
    for start in order {
        let Some(mut b) = from.get_mut(&start).and_then(Vec::pop) else { continue };
        let mut path = vec![start];
        loop {
            // Where contours touch, each goes its own way.
            if let Some(i) = path.iter().position(|v| *v == b) {
                let l = path.split_off(i);
                if l.len() < 3 {
                    return None;
                }
                let n = newell_of(&l, verts).dot(like.n);
                if n > 0.0 { outer.push((l, n)) } else { holes.push(l) }
                if path.is_empty() {
                    break;
                }
            }
            path.push(b);
            b = from.get_mut(&b).and_then(Vec::pop)?;
        }
    }
    let basis = Basis::new(verts[like.loops[0][0] as usize], like.n);
    let flat = |l: &[u32]| -> Vec<DVec2> { l.iter().map(|v| basis.to2(verts[*v as usize])).collect() };
    // Smallest first, so that a hole goes to the innermost contour round it.
    outer.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<Part> = outer.into_iter().map(|(l, _)| Part { loops: vec![l], ..like.clone() }).collect();
    if let [one] = &mut out[..] {
        one.loops.extend(holes);
        return Some(out);
    }
    let shapes: Vec<Vec<DVec2>> = out.iter().map(|f| flat(&f.loops[0])).collect();
    for h in holes {
        let pts = flat(&h);
        let mid = crate::geom::interior_point(std::slice::from_ref(&pts))?;
        let i = shapes.iter().position(|s| inside(mid, [&s[..]]))?;
        out[i].loops.push(h);
    }
    (!out.is_empty()).then_some(out)
}

/// Removes corners where only two edges meet in a straight line. Gives the halves
/// that went, with the edge that took their place.
fn straighten(faces: &mut [Part], verts: &[DVec3], lines: &HashMap<(u32, u32), u32>, tol: f64) -> HashMap<(u32, u32), (u32, u32)> {
    let mut near: HashMap<u32, Vec<u32>> = HashMap::new();
    let edges: HashSet<(u32, u32)> = adjacency(faces).into_keys().chain(lines.keys().copied()).collect();
    for (a, b) in &edges {
        near.entry(*a).or_default().push(*b);
        near.entry(*b).or_default().push(*a);
    }
    let mut room: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut corners: Vec<Vec<usize>> = faces.iter().map(|f| f.loops.iter().map(Vec::len).collect()).collect();
    for (i, f) in faces.iter().enumerate() {
        f.loops.iter().flatten().for_each(|v| room.entry(*v).or_default().push(i));
    }
    let mut gone: HashSet<u32> = HashSet::new();
    let mut replaced: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    let mut all: Vec<u32> = near.keys().copied().collect();
    all.sort_unstable();
    for v in all {
        let [a, b] = near[&v][..] else { continue };
        let [p, q, r] = [a, v, b].map(|i| verts[i as usize]);
        let (Some(d), Some(e)) = ((q - p).try_normalize(), (r - q).try_normalize()) else { continue };
        let off = (q - p).cross((r - p).normalize_or_zero()).length();
        let curve = |x: u32| lines.get(&key(x, v)).copied();
        if d.dot(e) < 0.999_999 || off > tol * 0.1 || near[&a].contains(&b) || curve(a).unwrap_or(0) + curve(b).unwrap_or(0) > 0 || curve(a) != curve(b) {
            continue;
        }
        let Some(used) = room.get(&v) else { continue };
        let which: Vec<(usize, usize)> = used.iter().filter_map(|&f| Some((f, faces[f].loops.iter().position(|l| l.contains(&v))?))).collect();
        if which.iter().any(|&(f, l)| corners[f][l] <= 3) {
            continue;
        }
        which.iter().for_each(|&(f, l)| corners[f][l] -= 1);
        for (x, y) in [(a, b), (b, a)] {
            near.get_mut(&x).unwrap().iter_mut().filter(|n| **n == v).for_each(|n| *n = y);
        }
        replaced.insert(key(a, v), key(a, b));
        replaced.insert(key(b, v), key(a, b));
        gone.insert(v);
    }
    for f in faces {
        f.loops.iter_mut().for_each(|l| l.retain(|v| !gone.contains(v)));
    }
    // Halves of halves lead on to the last edge.
    let halves: Vec<_> = replaced.keys().copied().collect();
    for h in halves {
        let mut to = replaced[&h];
        while let Some(t) = replaced.get(&to) {
            to = *t;
        }
        replaced.insert(h, to);
    }
    replaced
}
