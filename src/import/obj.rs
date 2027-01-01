//! Wavefront OBJ with its material library.

use super::{Beside, MOST_FACES, MOST_VERTS, Progress, Raw, RawDef, RawFace, RawLine, RawMaterial, Trouble, Up};
use glam::{DAffine3, DVec2, DVec3};
use std::collections::HashMap;

/// Numbers start at 1, and count from the end when negative.
fn index(s: &str, n: usize) -> Option<usize> {
    let i: i64 = s.parse().ok()?;
    let i = if i < 0 { n as i64 + i } else { i - 1 };
    usize::try_from(i).ok().filter(|i| *i < n)
}
fn numbers(s: &str) -> impl Iterator<Item = f64> + '_ {
    s.split_ascii_whitespace().map_while(|x| x.parse().ok())
}

pub fn read(b: &[u8], beside: &Beside, p: &Progress) -> Result<Raw, Trouble> {
    let text = String::from_utf8_lossy(b);
    // A backslash continues a line.
    let text = if text.contains("\\\n") || text.contains("\\\r\n") { text.replace("\\\r\n", " ").replace("\\\n", " ").into() } else { text };
    let mut raw = Raw { up: Up::Y, ..Raw::default() };
    let (mut verts, mut places): (Vec<DVec3>, Vec<DVec2>) = (vec![], vec![]);
    let mut known: HashMap<String, u32> = HashMap::new();
    // One part for each object, with its own numbering of the vertices it uses.
    let mut parts: Vec<RawDef> = vec![RawDef::default()];
    let mut local: HashMap<u32, u32> = HashMap::new();
    let (mut material, mut faces, mut any) = (None, 0, false);
    for (i, line) in text.lines().enumerate() {
        if i % 16384 == 0 {
            p.at(line.as_ptr() as usize - text.as_ptr() as usize, text.len())?;
            if faces > MOST_FACES || verts.len() > MOST_VERTS {
                return Err(Trouble::TooLarge);
            }
        }
        let line = line.split('#').next().unwrap_or_default().trim();
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let mut vertex = |v: usize, part: &mut RawDef| {
            *local.entry(v as u32).or_insert_with(|| {
                part.verts.push(verts[v]);
                part.verts.len() as u32 - 1
            })
        };
        match word {
            "v" => {
                let mut n = numbers(rest);
                let mut c = || n.next().unwrap_or(f64::NAN);
                verts.push(DVec3::new(c(), c(), c()));
                any = true;
            }
            "vt" => {
                let mut n = numbers(rest);
                places.push(DVec2::new(n.next().unwrap_or(0.0), n.next().unwrap_or(0.0)));
            }
            "f" => {
                let part = parts.last_mut().unwrap();
                let (mut l, mut uv) = (vec![], vec![]);
                let mut whole = true;
                for c in rest.split_ascii_whitespace() {
                    let mut c = c.split('/');
                    match c.next().and_then(|s| index(s, verts.len())) {
                        Some(v) => l.push(vertex(v, part)),
                        None => whole = false,
                    }
                    uv.extend(c.next().and_then(|s| index(s, places.len())).map(|t| places[t]));
                }
                if !whole || l.len() < 3 {
                    raw.skip("damaged faces");
                    continue;
                }
                if uv.len() != l.len() {
                    uv.clear();
                }
                faces += 1;
                part.faces.push(RawFace { loops: vec![l], material, uv });
            }
            "l" => {
                let part = parts.last_mut().unwrap();
                let ids = rest.split_ascii_whitespace().filter_map(|c| index(c.split('/').next()?, verts.len()));
                let points: Vec<u32> = ids.map(|v| vertex(v, part)).collect();
                if points.len() > 1 {
                    part.lines.push(RawLine { points, curve: false });
                }
            }
            "o" | "g" => {
                let part = parts.last_mut().unwrap();
                if part.faces.is_empty() && part.lines.is_empty() {
                    // Our own names end in a number that keeps them apart.
                    part.name = name(rest);
                } else if parts.len() < super::MOST_DEFS {
                    parts.push(RawDef { name: name(rest), ..RawDef::default() });
                    local.clear();
                }
            }
            "usemtl" => {
                let n = raw.materials.len() as u32;
                let i = *known.entry(rest.to_owned()).or_insert(n);
                if i == n {
                    raw.materials.push(RawMaterial { name: rest.into(), color: [200; 3], alpha: 1.0, picture: None });
                }
                material = Some(i);
            }
            "mtllib" => match beside.read(rest) {
                Some(lib) => library(&String::from_utf8_lossy(&lib), beside, &mut known, &mut raw),
                None => raw.skip("missing material library"),
            },
            "curv" | "curv2" | "surf" => raw.skip("free-form curves and surfaces"),
            _ => {}
        }
    }
    if !any {
        return Err(Trouble::Damaged);
    }
    parts.retain(|p| !p.faces.is_empty() || !p.lines.is_empty());
    if parts.len() > 1 {
        let insts = (1..=parts.len()).map(|i| (i, DAffine3::IDENTITY)).collect();
        raw.defs.push(RawDef { insts, ..RawDef::default() });
    }
    raw.defs.extend(parts);
    Ok(raw)
}

fn name(s: &str) -> String {
    let s: String = s.replace('_', " ").chars().take(100).collect();
    match s.rsplit_once('.') {
        Some((stem, n)) if !stem.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => stem.into(),
        _ => s,
    }
}

fn library(text: &str, beside: &Beside, known: &mut HashMap<String, u32>, raw: &mut Raw) {
    let mut at: Option<usize> = None;
    for line in text.lines().map(str::trim) {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if word.eq_ignore_ascii_case("newmtl") {
            let i = *known.entry(rest.to_owned()).or_insert(raw.materials.len() as u32) as usize;
            if i == raw.materials.len() {
                raw.materials.push(RawMaterial { name: rest.into(), color: [200; 3], alpha: 1.0, picture: None });
            }
            at = Some(i);
            continue;
        }
        let Some(m) = at.and_then(|i| raw.materials.get_mut(i)) else { continue };
        match &word.to_ascii_lowercase()[..] {
            "kd" => {
                let c: Vec<f64> = numbers(rest).collect();
                if let [r, g, b, ..] = c[..] {
                    m.color = [r, g, b].map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
            "d" => m.alpha = numbers(rest.trim_start_matches("-halo")).next().unwrap_or(1.0),
            "tr" => m.alpha = 1.0 - numbers(rest).next().unwrap_or(0.0),
            "map_kd" => {
                let file = without_options(rest);
                match beside.read(file) {
                    Some(b) => m.picture = Some((file.into(), b)),
                    None => raw.skip("missing pictures"),
                }
            }
            _ => {}
        }
    }
}

/// Options such as `-s 1 1 1` may come before the file's name, which may hold spaces.
fn without_options(mut s: &str) -> &str {
    while let Some(r) = s.strip_prefix('-') {
        let (option, mut rest) = r.split_once(char::is_whitespace).unwrap_or((r, ""));
        let most = match option {
            "o" | "s" | "t" => 3,
            "mm" => 2,
            _ => 1,
        };
        for k in 0..most {
            rest = rest.trim_start();
            let (w, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            // Fewer numbers than allowed may be given.
            if k > 0 && w.parse::<f64>().is_err() {
                break;
            }
            rest = after;
        }
        s = rest.trim_start();
    }
    s
}
