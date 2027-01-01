//! Binary glTF 2.0.

use super::{MOST_DEFS, MOST_DEPTH, MOST_FACES, MOST_VERTS, Progress, Raw, RawDef, RawFace, RawLine, RawMaterial, Trouble, Up};
use crate::export::encoded;
use glam::{DAffine3, DMat3, DMat4, DQuat, DVec2, DVec3, DVec4};
use serde_json::Value;
use std::collections::HashMap;

fn list<'a>(v: &'a Value, name: &str) -> &'a [Value] {
    v.get(name).and_then(Value::as_array).map_or(&[], |a| a)
}
fn index(v: &Value, name: &str) -> Option<usize> {
    usize::try_from(v.get(name)?.as_u64()?).ok()
}
fn floats<const N: usize>(v: &Value, name: &str) -> Option<[f64; N]> {
    let a = v.get(name)?.as_array()?;
    let l: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
    l.try_into().ok()
}

struct File<'a> {
    json: Value,
    bin: &'a [u8],
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl<'a> File<'a> {
    fn open(b: &'a [u8]) -> Option<Self> {
        if word(b, 0)? != 0x4654_6C67 || word(b, 4)? != 2 {
            return None;
        }
        let (mut at, mut json, mut bin) = (12usize, None, &b[..0]);
        while let (Some(len), Some(kind)) = (word(b, at), word(b, at + 4)) {
            let data = b.get(at + 8..(at + 8).checked_add(len as usize)?)?;
            match kind {
                // serde_json refuses deep nesting by itself.
                0x4E4F_534A if json.is_none() => json = serde_json::from_slice(data).ok(),
                0x004E_4942 if bin.is_empty() => bin = data,
                _ => {}
            }
            at += 8 + data.len().next_multiple_of(4);
        }
        Some(Self { json: json?, bin })
    }
    fn view(&self, i: usize) -> Option<(&'a [u8], Option<usize>)> {
        let v = list(&self.json, "bufferViews").get(i)?;
        // The first buffer is the one in this file; others would be files of their own.
        let own = index(v, "buffer") == Some(0) && list(&self.json, "buffers").first()?.get("uri").is_none();
        let from = index(v, "byteOffset").unwrap_or(0);
        let data = self.bin.get(from..from.checked_add(index(v, "byteLength")?)?)?;
        own.then_some((data, index(v, "byteStride")))
    }
    /// Values of an accessor, `n` to an item.
    fn accessor(&self, i: usize, n: usize) -> Option<Vec<f64>> {
        let a = list(&self.json, "accessors").get(i)?;
        let count = index(a, "count")?;
        let kind = index(a, "componentType")?;
        let width = [1, 1, 2, 2, 0, 4, 4].get(kind.checked_sub(5120)?).copied().filter(|w| *w > 0)?;
        let items = match a.get("type")?.as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        if items < n || count > MOST_FACES * 3 || a.get("sparse").is_some() {
            return None;
        }
        let (data, stride) = self.view(index(a, "bufferView")?)?;
        let stride = stride.unwrap_or(width * items).max(width * items);
        let data = data.get(index(a, "byteOffset").unwrap_or(0)..)?;
        if count == 0 || data.len() < (count - 1).checked_mul(stride)?.checked_add(width * items)? {
            return None;
        }
        let whole = a.get("normalized").and_then(Value::as_bool) != Some(true);
        let value = |b: &[u8]| -> f64 {
            let (v, most) = match kind {
                5120 => (b[0] as i8 as f64, 127.0),
                5121 => (b[0] as f64, 255.0),
                5122 => (i16::from_le_bytes([b[0], b[1]]) as f64, 32767.0),
                5123 => (u16::from_le_bytes([b[0], b[1]]) as f64, 65535.0),
                5125 => (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64, 1.0),
                _ => (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64, 1.0),
            };
            if whole { v } else { v / most }
        };
        Some((0..count).flat_map(|i| (0..n).map(move |k| i * stride + k * width)).map(|at| value(&data[at..])).collect())
    }
}

pub fn read(b: &[u8], p: &Progress) -> Result<Raw, Trouble> {
    let f = File::open(b).ok_or(Trouble::Damaged)?;
    let mut raw = Raw { unit: Some(1.0), up: Up::Y, ..Raw::default() };
    raw.defs.push(RawDef::default());
    for m in list(&f.json, "materials") {
        let m = material(&f, m, &mut raw);
        raw.materials.push(m);
    }
    let meshes = list(&f.json, "meshes");
    let nodes = list(&f.json, "nodes");
    if nodes.len() > MOST_DEFS || meshes.len() > MOST_DEFS {
        return Err(Trouble::TooLarge);
    }
    let mut used: HashMap<usize, usize> = HashMap::new();
    for n in nodes.iter().filter_map(|n| index(n, "mesh")) {
        *used.entry(n).or_default() += 1;
    }
    let (mut faces, mut verts) = (0, 0);
    let mut shape: Vec<usize> = vec![];
    for (i, m) in meshes.iter().enumerate() {
        p.at(i, meshes.len())?;
        let d = mesh(&f, m, used.get(&i).is_some_and(|n| *n > 1), &mut raw);
        faces += d.faces.len() + d.lines.len();
        verts += d.verts.len();
        if faces > MOST_FACES || verts > MOST_VERTS {
            return Err(Trouble::TooLarge);
        }
        shape.push(raw.defs.len());
        raw.defs.push(d);
    }
    let scene = index(&f.json, "scene").unwrap_or(0);
    let roots: Vec<usize> = match list(&f.json, "scenes").get(scene) {
        Some(s) => list(s, "nodes").iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect(),
        None => (0..nodes.len()).collect(),
    };
    let mut w = Walk { nodes, shape: &shape, seen: vec![false; nodes.len()], raw: &mut raw };
    let insts: Vec<_> = roots.into_iter().filter_map(|n| w.node(n, 0)).collect();
    raw.defs[0].insts = insts;
    if nodes.is_empty() {
        raw.defs[0].insts = shape.iter().map(|d| (*d, DAffine3::IDENTITY)).collect();
    }
    Ok(raw)
}

struct Walk<'a> {
    nodes: &'a [Value],
    shape: &'a [usize],
    /// A node has one parent, so none may turn up twice.
    seen: Vec<bool>,
    raw: &'a mut Raw,
}

impl Walk<'_> {
    fn node(&mut self, i: usize, depth: usize) -> Option<(usize, DAffine3)> {
        let n = self.nodes.get(i)?;
        if std::mem::replace(self.seen.get_mut(i)?, true) {
            return None;
        }
        if depth > MOST_DEPTH {
            self.raw.skip("too deeply nested");
            return None;
        }
        let mut insts: Vec<(usize, DAffine3)> = vec![];
        if let Some(d) = index(n, "mesh").and_then(|m| self.shape.get(m)) {
            insts.push((*d, DAffine3::IDENTITY));
        }
        for c in list(n, "children").iter().filter_map(Value::as_u64) {
            insts.extend(self.node(c as usize, depth + 1));
        }
        let at = placement(n);
        match insts[..] {
            [] => None,
            [(d, xf)] => Some((d, at * xf)),
            _ => {
                let name = n.get("name").and_then(Value::as_str).unwrap_or_default().chars().take(100).collect();
                self.raw.defs.push(RawDef { name, insts, ..RawDef::default() });
                Some((self.raw.defs.len() - 1, at))
            }
        }
    }
}

fn placement(n: &Value) -> DAffine3 {
    if let Some(m) = floats::<16>(n, "matrix") {
        let m = DMat4::from_cols_array(&m);
        return DAffine3 { matrix3: DMat3::from_mat4(m), translation: m.w_axis.truncate() };
    }
    let t = floats::<3>(n, "translation").map_or(DVec3::ZERO, DVec3::from);
    let s = floats::<3>(n, "scale").map_or(DVec3::ONE, DVec3::from);
    let r = floats::<4>(n, "rotation").and_then(|q| DVec4::from(q).try_normalize()).map_or(DQuat::IDENTITY, DQuat::from_vec4);
    DAffine3::from_scale_rotation_translation(s, r, t)
}

fn mesh(f: &File, m: &Value, component: bool, raw: &mut Raw) -> RawDef {
    let name = m.get("name").and_then(Value::as_str).unwrap_or_default().chars().take(100).collect();
    let mut d = RawDef { name, component, ..RawDef::default() };
    for part in list(m, "primitives") {
        // Many parts can share one set of points, so a small file can unfold into anything.
        if d.verts.len() > MOST_VERTS || d.faces.len() + d.lines.len() > MOST_FACES {
            break;
        }
        let Some(a) = part.get("attributes") else { continue };
        if part.pointer("/extensions/KHR_draco_mesh_compression").is_some() {
            raw.skip("compressed meshes");
            continue;
        }
        let Some(pos) = index(a, "POSITION").and_then(|i| f.accessor(i, 3)) else {
            raw.skip("damaged meshes");
            continue;
        };
        let first = d.verts.len() as u32;
        let n = (pos.len() / 3) as u32;
        d.verts.extend(pos.as_chunks::<3>().0.iter().map(|p| DVec3::from(*p)));
        let uv = index(a, "TEXCOORD_0").and_then(|i| f.accessor(i, 2)).filter(|u| u.len() / 2 >= n as usize);
        let order: Vec<u32> = match index(part, "indices") {
            Some(i) => match f.accessor(i, 1) {
                // Too large a number is caught with the others below.
                Some(l) => l.into_iter().map(|x| x as u32).collect(),
                None => {
                    raw.skip("damaged meshes");
                    continue;
                }
            },
            None => (0..n).collect(),
        };
        let material = index(part, "material").filter(|m| *m < raw.materials.len()).map(|m| m as u32);
        let mut bad = false;
        let mut face = |t: [u32; 3]| {
            if t.iter().any(|v| *v >= n) {
                bad = true;
                return;
            }
            // Pictures are upside down here.
            let uv = uv.as_ref().map_or(vec![], |u| t.iter().map(|&v| DVec2::new(u[v as usize * 2], 1.0 - u[v as usize * 2 + 1])).collect());
            d.faces.push(RawFace { loops: vec![t.iter().map(|v| v + first).collect()], material, uv });
        };
        let mode = index(part, "mode").unwrap_or(4);
        match mode {
            4 => order.as_chunks::<3>().0.iter().for_each(|t| face(*t)),
            5 => order.windows(3).enumerate().for_each(|(i, t)| face(if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] })),
            6 => order.windows(2).skip(1).for_each(|t| face([order[0], t[0], t[1]])),
            1..=3 => {
                if order.iter().any(|v| *v >= n) {
                    bad = true;
                } else if mode == 1 {
                    d.lines.extend(order.as_chunks::<2>().0.iter().map(|l| RawLine { points: l.map(|v| v + first).to_vec(), curve: false }));
                } else {
                    let closing = (mode == 2).then(|| order.first().copied()).flatten();
                    let points = order.iter().copied().chain(closing).map(|v| v + first).collect();
                    d.lines.push(RawLine { points, curve: false });
                }
            }
            _ => {}
        }
        if bad {
            raw.skip("damaged faces");
        }
    }
    d
}

fn material(f: &File, m: &Value, raw: &mut Raw) -> RawMaterial {
    let pbr = &m["pbrMetallicRoughness"];
    let c = floats::<4>(pbr, "baseColorFactor").unwrap_or([1.0; 4]);
    let clear = m.get("alphaMode").and_then(Value::as_str) == Some("BLEND");
    let name: String = m.get("name").and_then(Value::as_str).unwrap_or_default().chars().take(100).collect();
    let mut out = RawMaterial { name, color: [c[0], c[1], c[2]].map(encoded), alpha: if clear { c[3] } else { 1.0 }, picture: None };
    if let Some(t) = pbr.get("baseColorTexture").and_then(|t| index(t, "index")) {
        let image = list(&f.json, "textures").get(t).and_then(|t| index(t, "source")).and_then(|i| list(&f.json, "images").get(i));
        let bytes = image.and_then(|i| f.view(index(i, "bufferView")?));
        match bytes {
            Some((b, _)) => out.picture = Some((image.and_then(|i| i.get("name")?.as_str()).unwrap_or("image").into(), b.to_vec())),
            None => raw.skip("missing pictures"),
        }
    }
    out
}
