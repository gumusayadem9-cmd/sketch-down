//! STL, binary and text. Stored normals are ignored: many programs write zeros.

use super::{MOST_FACES, Progress, Raw, RawDef, RawFace, Trouble};
use glam::DVec3;
use std::collections::HashMap;

pub fn read(b: &[u8], p: &Progress) -> Result<Raw, Trouble> {
    let count = b.get(80..84).map_or(0, |n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize);
    // Some binary files begin with "solid" too; the size tells them apart. A few writers add something at the end.
    let binary = b.len() >= 84 && (b.len() - 84 == count.saturating_mul(50) || !text_like(b));
    let mut s = Soup::default();
    if binary {
        let n = count.min((b.len() - 84) / 50);
        if n > MOST_FACES {
            return Err(Trouble::TooLarge);
        }
        for (i, t) in b[84..].as_chunks::<50>().0.iter().take(n).enumerate() {
            let f = |k: usize| f32::from_le_bytes([t[k], t[k + 1], t[k + 2], t[k + 3]]) as f64;
            s.add([12, 24, 36].map(|k| DVec3::new(f(k), f(k + 4), f(k + 8))));
            if i % 65536 == 0 {
                p.at(i, n)?;
            }
        }
    } else {
        let text = String::from_utf8_lossy(b);
        let (mut corners, mut at) = (vec![], 0);
        let mut words = text.split_ascii_whitespace();
        while let Some(w) = words.next() {
            if w.eq_ignore_ascii_case("vertex") {
                let mut c = || words.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(f64::NAN);
                corners.push(DVec3::new(c(), c(), c()));
            } else if w.eq_ignore_ascii_case("endloop") || w.eq_ignore_ascii_case("endfacet") {
                if let [a, b, c] = corners[..] {
                    s.add([a, b, c]);
                }
                corners.clear();
            }
            at += 1;
            if at % 65536 == 0 {
                p.at(w.as_ptr() as usize - text.as_ptr() as usize, text.len())?;
                if s.faces.len() > MOST_FACES {
                    return Err(Trouble::TooLarge);
                }
            }
        }
        if at == 0 || !text_like(b) {
            return Err(Trouble::Damaged);
        }
    }
    let def = RawDef { verts: s.verts, faces: s.faces, ..RawDef::default() };
    Ok(Raw { defs: vec![def], ..Raw::default() })
}

fn text_like(b: &[u8]) -> bool {
    let start = b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(0);
    b[start..].get(..5).is_some_and(|s| s.eq_ignore_ascii_case(b"solid")) && !b[..b.len().min(1000)].contains(&0)
}

/// Triangles that share equal corners.
#[derive(Default)]
struct Soup {
    at: HashMap<[u64; 3], u32>,
    verts: Vec<DVec3>,
    faces: Vec<RawFace>,
}

impl Soup {
    fn add(&mut self, t: [DVec3; 3]) {
        let t = t.map(|q| {
            *self.at.entry(q.to_array().map(f64::to_bits)).or_insert_with(|| {
                self.verts.push(q);
                self.verts.len() as u32 - 1
            })
        });
        self.faces.push(RawFace { loops: vec![t.to_vec()], ..RawFace::default() });
    }
}
