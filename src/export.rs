//! Mesh export for other 3D software and 3D printing.

use crate::frame::{mirrored, normal_matrix};
use crate::material::Materials;
use crate::model::{Face, Model};
use glam::DAffine3;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

/// A placed face's triangles, wound around its outward normal.
fn triangles(m: &Model, f: &Face, flip: bool) -> Vec<[u32; 3]> {
    let mut t = m.triangles(f);
    if flip {
        t.iter_mut().for_each(|t| t.swap(1, 2));
    }
    t
}

/// Binary STL in millimetres, the unit slicers assume.
pub fn stl(parts: &[(&Model, DAffine3)]) -> Vec<u8> {
    let tris: Vec<_> = parts
        .iter()
        .flat_map(|(m, xf)| {
            let (flip, normals) = (mirrored(xf), normal_matrix(xf));
            m.faces().flat_map(move |(_, f)| {
                let n = (normals * f.n).normalize_or_zero();
                triangles(m, f, flip).into_iter().map(move |t| (n, t.map(|v| xf.transform_point3(m.v(v)))))
            })
        })
        .collect();
    let mut out = vec![0u8; 80];
    out[..11].copy_from_slice(b"sketch-down");
    out.extend((tris.len() as u32).to_le_bytes());
    for (n, t) in tris {
        for v in [n, t[0] * 1000.0, t[1] * 1000.0, t[2] * 1000.0] {
            for c in v.as_vec3().to_array() {
                out.extend(c.to_le_bytes());
            }
        }
        out.extend([0, 0]);
    }
    out
}

/// Wavefront OBJ (metres, Y up) and its material library.
pub fn obj(parts: &[(&Model, DAffine3)], mtl_name: &str, all: &Materials) -> (String, String) {
    let (mut o, mut lib) = (format!("# sketch-down\nmtllib {mtl_name}\n"), String::new());
    let mut colors = BTreeSet::new();
    let mut n = 0;
    for (k, (m, xf)) in parts.iter().enumerate().filter(|(_, p)| p.0.faces().next().is_some()) {
        writeln!(o, "o part{k}").unwrap();
        let mut ix = HashMap::new();
        for (i, p) in m.verts() {
            n += 1;
            ix.insert(i, n);
            let p = xf.transform_point3(p);
            writeln!(o, "v {} {} {}", p.x, p.z, -p.y).unwrap();
        }
        let flip = mirrored(xf);
        let mut by_color: BTreeMap<[u8; 3], Vec<[u32; 3]>> = BTreeMap::new();
        for (_, f) in m.faces() {
            by_color.entry(f.color.and_then(|c| all.rgb(c)).unwrap_or([240, 240, 236])).or_default().extend(triangles(m, f, flip));
        }
        for (c, tris) in by_color {
            writeln!(o, "usemtl {}", material(c)).unwrap();
            colors.insert(c);
            for t in tris {
                writeln!(o, "f {} {} {}", ix[&t[0]], ix[&t[1]], ix[&t[2]]).unwrap();
            }
        }
    }
    for c in colors {
        let k = c.map(|x| (x as f32 / 255.0).powf(2.2));
        writeln!(lib, "newmtl {}\nKd {:.4} {:.4} {:.4}\n", material(c), k[0], k[1], k[2]).unwrap();
    }
    (o, lib)
}

fn material(c: [u8; 3]) -> String {
    format!("c{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    #[test]
    fn exports_cube() {
        let mut m = Model::default();
        let p = [dvec3(0., 0., 0.), dvec3(1., 0., 0.), dvec3(1., 1., 0.), dvec3(0., 1., 0.)];
        m.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
        let f = m.faces().next().unwrap().0;
        m.push_pull(f, 1.0);
        assert_eq!(stl(&[(&m, DAffine3::IDENTITY)]).len(), 84 + 12 * 50);
        let (o, _) = obj(&[(&m, DAffine3::IDENTITY), (&m, DAffine3::from_translation(dvec3(5., 0., 0.)))], "a.mtl", &Materials::default());
        assert!(o.contains("v 6 1 -1"));
        // The second part refers to its own vertices.
        let max = o.lines().filter(|l| l.starts_with("f ")).flat_map(|l| l[2..].split(' ')).filter_map(|i| i.parse().ok()).max();
        assert_eq!(max, Some(16));
        assert_eq!(o.lines().filter(|l| l.starts_with("f ")).count(), 24);
        assert_eq!(o.lines().filter(|l| l.starts_with("v ")).count(), 16);
    }
}
