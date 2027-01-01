//! Wavefront OBJ (metres, Y up) with its material library. Colours are written as they
//! are shown, which is how SketchUp and most readers take them.

use super::{Coats, Files, convex, lines, placed, places, sides, smooth_normals, triangles};
use crate::doc::Tree;
use crate::frame::{mirrored, normal_matrix};
use std::collections::HashMap;
use std::fmt::Write;

/// `stem` is the file's name without its ending.
pub fn write(t: &Tree, stem: &str) -> Files {
    let mut o = format!("# sketch-down, metres\nmtllib {stem}.mtl\n");
    let mut coats = Coats::new(t.materials);
    let (mut nv, mut nt, mut nn, mut k) = (0, 0, 0, 0);
    placed(t, &mut |node, xf, _| {
        let m = node.model;
        if m.is_empty() {
            return;
        }
        k += 1;
        let name: String = node.name.chars().map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect();
        writeln!(o, "o {}{k}", if name.is_empty() { String::new() } else { format!("{name}.") }).unwrap();
        let mut at = HashMap::new();
        for (i, p) in m.verts() {
            nv += 1;
            at.insert(i, nv);
            let p = xf.transform_point3(p);
            writeln!(o, "v {} {} {}", p.x, p.z, -p.y).unwrap();
        }
        let (flip, normals, soft) = (mirrored(&xf), normal_matrix(&xf), smooth_normals(m));
        let mut faces: Vec<_> = node.faces().flat_map(|(i, f, p)| sides(p).map(move |s| (i, f, s))).map(|(i, f, (p, back))| (coats.of(p), i, f, p, back)).collect();
        faces.sort_by_key(|f| (f.0, f.1));
        let mut last = usize::MAX;
        for (c, i, f, p, back) in faces {
            if c != last {
                last = c;
                writeln!(o, "usemtl {}", coats.list[c].code).unwrap();
            }
            // Each corner gets a picture place and a normal of its own where there are any.
            let mut tail: HashMap<u32, String> = HashMap::new();
            let place = coats.list[c].texture.as_ref().map(|(t, _)| places(f, p, t));
            let curved = f.loops.iter().flatten().any(|v| soft.contains_key(&(i, *v)));
            for &v in f.loops.iter().flatten() {
                let mut s = String::new();
                if let Some(place) = &place {
                    let q = place(m.v(v));
                    nt += 1;
                    writeln!(o, "vt {} {}", q.x, q.y).unwrap();
                    write!(s, "/{nt}").unwrap();
                }
                if curved {
                    let n = (normals * soft.get(&(i, v)).copied().unwrap_or(f.n)).normalize_or_zero() * if back { -1.0 } else { 1.0 };
                    nn += 1;
                    writeln!(o, "vn {:.6} {:.6} {:.6}", n.x, n.z, -n.y).unwrap();
                    write!(s, "{}/{nn}", if place.is_some() { "" } else { "/" }).unwrap();
                }
                tail.insert(v, s);
            }
            let parts: Vec<Vec<u32>> = if convex(m, f) {
                let mut l = f.loops[0].clone();
                if flip != back {
                    l.reverse();
                }
                vec![l]
            } else {
                triangles(m, f, flip != back).iter().map(|t| t.to_vec()).collect()
            };
            for l in parts {
                o.push('f');
                l.iter().for_each(|v| write!(o, " {}{}", at[v], tail[v]).unwrap());
                o.push('\n');
            }
        }
        for [a, b] in lines(node, false) {
            writeln!(o, "l {} {}", at[&a], at[&b]).unwrap();
        }
    });
    let mut lib = String::from("# sketch-down\n");
    for c in &coats.list {
        let [r, g, b] = c.rgb.map(|x| x as f64 / 255.0);
        writeln!(lib, "newmtl {}\nKd {r:.4} {g:.4} {b:.4}\nd {:.4}", c.code, c.alpha).unwrap();
        if let Some((_, file)) = &c.texture {
            writeln!(lib, "map_Kd {stem}/{file}").unwrap();
        }
        lib.push('\n');
    }
    let mut beside = coats.pictures(stem);
    beside.push((format!("{stem}.mtl"), lib.into_bytes()));
    Files { main: o.into_bytes(), beside }
}
