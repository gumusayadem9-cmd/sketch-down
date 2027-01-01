//! Binary glTF 2.0: one file with meshes, colours and pictures, for viewers, games and Blender.

use super::{Coats, linear, places, sides, smooth_normals, triangles};
use crate::doc::Tree;
use glam::{DAffine3, DVec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    fn view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
        let mut v = json!({"buffer": 0, "byteOffset": self.bytes.len(), "byteLength": data.len()});
        if let Some(t) = target {
            v["target"] = t.into();
        }
        self.bytes.extend(data);
        self.views.push(v);
        self.views.len() - 1
    }
    fn floats<const N: usize>(&mut self, v: &[[f32; N]], bounds: bool) -> usize {
        let data: Vec<u8> = v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&data, Some(34962));
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": v.len(), "type": format!("VEC{N}")});
        if bounds {
            let of = |f: fn(f32, f32) -> f32| (0..N).map(|i| v.iter().map(|x| x[i]).reduce(f).unwrap_or(0.0)).collect::<Vec<f32>>();
            (a["min"], a["max"]) = (json!(of(f32::min)), json!(of(f32::max)));
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    fn indices(&mut self, v: &[u32]) -> usize {
        let data: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&data, Some(34963));
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": v.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }
}

/// Column by column, as glTF wants it.
fn matrix(xf: &DAffine3) -> Value {
    let (m, t) = (xf.matrix3, xf.translation);
    let col = |v: DVec3, w: f64| [v.x, v.y, v.z, w];
    json!([col(m.x_axis, 0.0), col(m.y_axis, 0.0), col(m.z_axis, 0.0), col(t, 1.0)].concat())
}

#[derive(Default)]
struct Part {
    pos: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    index: Vec<u32>,
}

pub fn write(t: &Tree) -> Vec<u8> {
    let mut coats = Coats::new(t.materials);
    let mut b = Buffer { bytes: vec![], views: vec![], accessors: vec![] };
    let mut meshes = vec![];
    // The mesh of each node and where its own origin is.
    let mut mesh_of: Vec<Option<(usize, DVec3)>> = vec![];
    for node in &t.nodes {
        let m = node.model;
        let centre = m.bounds().map_or(DVec3::ZERO, |(lo, hi)| (lo + hi) * 0.5);
        // Single precision has nothing left for detail far from the origin.
        let centre = if centre.length() > 1000.0 { centre.round() } else { DVec3::ZERO };
        let soft = smooth_normals(m);
        let mut parts: BTreeMap<usize, Part> = BTreeMap::new();
        for (i, f, p, back) in node.faces().flat_map(|(i, f, p)| sides(p).map(move |(p, back)| (i, f, p, back))) {
            let out = if back { -1.0 } else { 1.0 };
            let c = coats.of(p);
            let place = coats.list[c].texture.as_ref().map(|(t, _)| places(f, p, t));
            let part = parts.entry(c).or_default();
            let mut at: HashMap<u32, u32> = HashMap::new();
            for v in triangles(m, f, back).into_iter().flatten() {
                let k = *at.entry(v).or_insert_with(|| {
                    let q = m.v(v);
                    part.pos.push((q - centre).as_vec3().to_array());
                    part.normal.push(soft.get(&(i, v)).copied().unwrap_or(f.n).as_vec3().normalize().map(|x| x * out).to_array());
                    if let Some(place) = &place {
                        let uv = place(q);
                        part.uv.push([uv.x as f32, 1.0 - uv.y as f32]);
                    }
                    part.pos.len() as u32 - 1
                });
                part.index.push(k);
            }
        }
        let primitives: Vec<Value> = parts
            .into_iter()
            .filter(|(_, p)| !p.index.is_empty())
            .map(|(c, p)| {
                let mut a = json!({"POSITION": b.floats(&p.pos, true), "NORMAL": b.floats(&p.normal, false)});
                if !p.uv.is_empty() {
                    a["TEXCOORD_0"] = b.floats(&p.uv, false).into();
                }
                json!({"attributes": a, "indices": b.indices(&p.index), "material": c})
            })
            .collect();
        mesh_of.push((!primitives.is_empty()).then(|| {
            meshes.push(json!({"name": node.name, "primitives": primitives}));
            (meshes.len() - 1, centre)
        }));
    }

    // glTF has no shared nodes: every copy gets its own, all referring to the same meshes.
    let mut nodes: Vec<Value> = vec![];
    let mut todo = vec![(0, t.at, None::<usize>)];
    while let Some((k, xf, parent)) = todo.pop() {
        let i = nodes.len();
        let mut n = json!({"name": if k == 0 { "Model" } else { t.nodes[k].name }});
        if xf != DAffine3::IDENTITY {
            n["matrix"] = matrix(&xf);
        }
        nodes.push(n);
        match mesh_of[k] {
            Some((m, c)) if c == DVec3::ZERO => nodes[i]["mesh"] = m.into(),
            Some((m, c)) => {
                nodes[i]["children"] = json!([i + 1]);
                nodes.push(json!({"mesh": m, "translation": c.to_array()}));
            }
            None => {}
        }
        if let Some(p) = parent {
            match nodes[p].get_mut("children").and_then(Value::as_array_mut) {
                Some(l) => l.push(i.into()),
                None => nodes[p]["children"] = json!([i]),
            }
        }
        todo.extend(t.nodes[k].children.iter().rev().map(|(c, x)| (*c, *x, Some(i))));
    }
    // Ours has Z up, glTF has Y.
    let h = std::f64::consts::FRAC_1_SQRT_2;
    nodes.push(json!({"name": "Z up", "rotation": [-h, 0.0, 0.0, h], "children": [0]}));

    let (mut images, mut textures, mut materials) = (vec![], vec![], vec![]);
    for c in &coats.list {
        let [r, g, bl] = c.rgb.map(linear);
        let mut pbr = json!({"baseColorFactor": [r, g, bl, c.alpha], "metallicFactor": 0.0, "roughnessFactor": 0.9});
        let mut clear = c.alpha < 1.0;
        if let Some((t, _)) = &c.texture {
            let kind = if t.image.is_png() { "image/png" } else { "image/jpeg" };
            images.push(json!({"name": t.image.name, "mimeType": kind, "bufferView": b.view(&t.image.bytes, None)}));
            textures.push(json!({"source": images.len() - 1, "sampler": 0}));
            pbr["baseColorTexture"] = json!({"index": textures.len() - 1});
            // The picture is multiplied by the factor.
            pbr["baseColorFactor"] = json!([1.0, 1.0, 1.0, c.alpha]);
            clear |= t.image.clear;
        }
        let mut m = json!({"name": c.name, "pbrMetallicRoughness": pbr, "doubleSided": true});
        if clear {
            m["alphaMode"] = "BLEND".into();
        }
        materials.push(m);
    }
    while !b.bytes.len().is_multiple_of(4) {
        b.bytes.push(0);
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "sketch-down"},
        "scene": 0,
        "scenes": [{"nodes": [nodes.len() - 1]}],
        "nodes": nodes,
    });
    // Empty lists are not allowed.
    for (name, list) in [
        ("meshes", meshes), ("materials", materials), ("images", images), ("textures", textures),
        ("bufferViews", b.views), ("accessors", b.accessors),
    ] {
        if !list.is_empty() {
            root[name] = list.into();
        }
    }
    if root.get("textures").is_some() {
        root["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]);
    }
    if !b.bytes.is_empty() {
        root["buffers"] = json!([{"byteLength": b.bytes.len()}]);
    }

    let mut text = root.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut chunks = vec![(0x4E4F_534Au32, text)];
    if !b.bytes.is_empty() {
        chunks.push((0x004E_4942, b.bytes));
    }
    let total = 12 + chunks.iter().map(|c| 8 + c.1.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    [0x4654_6C67u32, 2, total as u32].iter().for_each(|x| out.extend(x.to_le_bytes()));
    for (kind, data) in chunks {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(data);
    }
    out
}
