//! Reading other programs' files. A format's reader turns bytes into `Raw`, which is
//! close to what the file says; `build` makes a document of it: welded, with coplanar
//! triangles joined into faces and normals turned outward.
//!
//! Files may come from anywhere. Readers must not trust counts, references or nesting in
//! them, and must never panic.

pub mod build;
pub mod dae;
pub mod dxf;
pub mod glb;
pub mod obj;
pub mod skp;
pub mod stl;

use crate::frame::usable;
use crate::look::Rgb;
use crate::material::picture::{MOST_BYTES, bare_name};
use glam::{DAffine3, DVec2, DVec3};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What a file may ask for. More would not be usable here anyway.
pub const MOST_FILE: u64 = 1 << 30;
pub const MOST_FACES: usize = 2_000_000;
pub const MOST_VERTS: usize = 6_000_000;
/// Definitions, and copies of them counting those within others.
pub const MOST_DEFS: usize = 100_000;
const MOST_COPIES: f64 = 200_000.0;
const MOST_MATERIALS: usize = 2000;
/// How deep groups may be nested.
pub const MOST_DEPTH: usize = 64;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Trouble {
    /// Not a file of this kind, or damaged beyond use.
    Damaged,
    TooLarge,
    Unreadable,
    /// Nothing in it that could be shown.
    Empty,
    Cancelled,
    TooSlow,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Stl,
    Obj,
    Dae,
    Dxf,
    Glb,
}

impl Kind {
    pub const ENDINGS: [&'static str; 5] = ["dae", "obj", "stl", "dxf", "glb"];
    pub fn of(path: &Path) -> Option<Self> {
        Some(match &path.extension()?.to_str()?.to_ascii_lowercase()[..] {
            "stl" => Self::Stl,
            "obj" => Self::Obj,
            "dae" => Self::Dae,
            "dxf" => Self::Dxf,
            "glb" => Self::Glb,
            _ => return None,
        })
    }
}

/// Shared with the thread that reads.
#[derive(Default)]
pub struct Progress {
    /// Of 1000.
    done: AtomicU32,
    stop: AtomicBool,
}

impl Progress {
    pub fn share(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / 1000.0
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    /// Called now and then by everything that takes long.
    pub fn at(&self, done: usize, of: usize) -> Result<(), Trouble> {
        self.done.store((done as f64 / of.max(1) as f64 * 1000.0) as u32, Ordering::Relaxed);
        if self.stop.load(Ordering::Relaxed) { Err(Trouble::Cancelled) } else { Ok(()) }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Up {
    X,
    Y,
    #[default]
    Z,
}

#[derive(Default)]
pub struct Raw {
    /// The first is the scene.
    pub defs: Vec<RawDef>,
    pub materials: Vec<RawMaterial>,
    /// Metres per unit, if the file says so.
    pub unit: Option<f64>,
    pub up: Up,
    /// The file lists its visible edges, and leaves out those of smooth surfaces.
    pub edges_known: bool,
    /// What was left out, by name.
    pub skipped: BTreeMap<String, usize>,
}

#[derive(Default)]
pub struct RawDef {
    pub name: String,
    pub component: bool,
    pub verts: Vec<DVec3>,
    pub faces: Vec<RawFace>,
    pub lines: Vec<RawLine>,
    pub insts: Vec<(usize, DAffine3)>,
}

#[derive(Default, Clone)]
pub struct RawFace {
    /// The outer contour, then holes, turning any way.
    pub loops: Vec<Vec<u32>>,
    pub material: Option<u32>,
    /// For each corner of the outer contour, one copy of the picture being 1 × 1.
    pub uv: Vec<DVec2>,
}

pub struct RawLine {
    pub points: Vec<u32>,
    pub curve: bool,
}

#[derive(Default, Clone)]
pub struct RawMaterial {
    pub name: String,
    pub color: Rgb,
    /// 0 to 1.
    pub alpha: f64,
    /// Name and content of a picture.
    pub picture: Option<(String, Vec<u8>)>,
}

impl Raw {
    pub fn skip(&mut self, what: &str) {
        // A hostile file must not grow the report without end.
        if self.skipped.len() < 50 || self.skipped.contains_key(what) {
            *self.skipped.entry(what.chars().take(40).collect()).or_default() += 1;
        }
    }
    /// Drops impossible placements, and what is placed nowhere.
    fn prune(&mut self) {
        let n = self.defs.len();
        for d in &mut self.defs {
            d.insts.retain(|(c, xf)| *c > 0 && *c < n && usable(xf));
        }
        let mut used = vec![false; n];
        let mut todo = if n > 0 { vec![0] } else { vec![] };
        while let Some(d) = todo.pop() {
            if !std::mem::replace(&mut used[d], true) {
                todo.extend(self.defs[d].insts.iter().map(|i| i.0));
            }
        }
        for (d, _) in self.defs.iter_mut().zip(used).filter(|(_, u)| !u) {
            *d = RawDef::default();
        }
    }
    pub fn face_count(&self) -> usize {
        self.defs.iter().map(|d| d.faces.len()).sum()
    }
    /// Extent of everything in the file's own units and axes. Refuses what would unfold
    /// into too many copies.
    pub fn extent(&self) -> Result<(DVec3, DVec3), Trouble> {
        let order = self.order();
        let n = self.defs.len();
        let mut copies = vec![1.0f64; n];
        let mut depth = vec![1usize; n];
        let mut faces = vec![0.0f64; n];
        let mut boxes: Vec<Option<(DVec3, DVec3)>> = vec![None; n];
        for &d in &order {
            let def = &self.defs[d];
            faces[d] = (def.faces.len() + def.lines.len()) as f64;
            let sound = def.verts.iter().filter(|p| sound(**p));
            let mut b = sound.fold(None, |b: Option<(DVec3, DVec3)>, p| Some(b.map_or((*p, *p), |(l, h)| (l.min(*p), h.max(*p)))));
            for (c, xf) in &def.insts {
                depth[d] = depth[d].max(1 + depth.get(*c).copied().unwrap_or(0));
                copies[d] += copies.get(*c).copied().unwrap_or(0.0);
                faces[d] += faces.get(*c).copied().unwrap_or(0.0);
                let Some((l, h)) = boxes.get(*c).copied().flatten() else { continue };
                for i in 0..8 {
                    let p = DVec3::new(if i & 1 == 0 { l.x } else { h.x }, if i & 2 == 0 { l.y } else { h.y }, if i & 4 == 0 { l.z } else { h.z });
                    let p = xf.transform_point3(p);
                    if sound_far(p) {
                        b = Some(b.map_or((p, p), |(l, h)| (l.min(p), h.max(p))));
                    }
                }
            }
            boxes[d] = b;
        }
        // Visiting the document goes as deep as this.
        if depth.iter().any(|d| *d > 2 * MOST_DEPTH) {
            return Err(Trouble::TooLarge);
        }
        if copies.first().is_some_and(|c| *c > MOST_COPIES) || faces.first().is_some_and(|f| *f > MOST_FACES as f64 * 4.0) {
            return Err(Trouble::TooLarge);
        }
        boxes.first().copied().flatten().ok_or(Trouble::Empty)
    }
    /// Definitions with those they contain first. References that lead back are as if absent.
    fn order(&self) -> Vec<usize> {
        let mut state = vec![0u8; self.defs.len()];
        let mut out = vec![];
        for start in 0..self.defs.len() {
            let mut stack = vec![(start, 0)];
            if state[start] > 0 {
                continue;
            }
            state[start] = 1;
            while let Some(&mut (d, ref mut k)) = stack.last_mut() {
                match self.defs[d].insts.get(*k) {
                    Some(&(c, _)) => {
                        *k += 1;
                        if state.get(c) == Some(&0) {
                            state[c] = 1;
                            stack.push((c, 0));
                        }
                    }
                    None => {
                        state[d] = 2;
                        out.push(d);
                        stack.pop();
                    }
                }
            }
        }
        out
    }
}

fn sound(p: DVec3) -> bool {
    p.is_finite() && p.abs().max_element() < 1e9
}
fn sound_far(p: DVec3) -> bool {
    p.is_finite() && p.abs().max_element() < 1e12
}

/// Where a file's pictures may be looked for: only in its own directory and below.
pub struct Beside {
    dir: Option<PathBuf>,
}

impl Beside {
    pub fn new(file: &Path) -> Self {
        Self { dir: file.parent().and_then(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }.canonicalize().ok()) }
    }
    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self { dir: None }
    }
    /// Finds a picture or library by the name a file gives it.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let dir = self.dir.as_ref()?;
        let name = name.trim().trim_start_matches("file://").replace('\\', "/");
        let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
        let safe = !name.starts_with('/') && parts.len() < 10 && parts.iter().all(|p| *p != ".." && !p.contains([':', '\0']));
        let bare = bare_name(&name);
        let tries = [safe.then(|| dir.join(parts.join("/"))), Some(dir.join(&bare))];
        tries.into_iter().flatten().find_map(|p| {
            // A link may still lead somewhere else.
            let p = p.canonicalize().ok().filter(|p| p.starts_with(dir))?;
            let m = std::fs::metadata(&p).ok()?;
            (m.is_file() && m.len() <= MOST_BYTES as u64).then(|| std::fs::read(p).ok())?
        })
    }
}

/// `%20` and the like, as used in addresses.
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match code.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn read(kind: Kind, bytes: &[u8], beside: &Beside, p: &Progress) -> Result<Raw, Trouble> {
    let mut raw = match kind {
        Kind::Stl => stl::read(bytes, p),
        Kind::Obj => obj::read(bytes, beside, p),
        Kind::Dae => dae::read(bytes, beside, p),
        Kind::Dxf => dxf::read(bytes, p),
        Kind::Glb => glb::read(bytes, p),
    }?;
    raw.prune();
    if raw.face_count() > MOST_FACES || raw.defs.len() > MOST_DEFS || raw.materials.len() > MOST_MATERIALS {
        return Err(Trouble::TooLarge);
    }
    if raw.defs.iter().all(|d| d.faces.is_empty() && d.lines.is_empty()) {
        return Err(Trouble::Empty);
    }
    Ok(raw)
}

pub fn read_file(path: &Path, p: &Progress) -> Result<Raw, Trouble> {
    let kind = Kind::of(path).ok_or(Trouble::Damaged)?;
    let len = std::fs::metadata(path).map_err(|_| Trouble::Unreadable)?.len();
    if len > MOST_FILE {
        return Err(Trouble::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(|_| Trouble::Unreadable)?;
    read(kind, &bytes, &Beside::new(path), p)
}

#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod tests;
