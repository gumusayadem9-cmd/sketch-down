//! COLLADA 1.4.1, laid out the way SketchUp writes it: definitions as library nodes,
//! faces as polygons with their holes, edges as lines, colours as they are shown.

use super::{Coats, Files, lines, places, sides, smooth_normals};
use crate::doc::Tree;
use crate::frame::mirrored;
use glam::{DAffine3, DVec2, DVec3};
use std::collections::BTreeMap;
use std::fmt::Write;

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Not allowed in XML, even written as numbers.
            c if (c as u32) < 32 && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}
/// A relative address; what is not plain is written as `%xx`.
fn address(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"/._-~".contains(&b) { out.push(b as char) } else { write!(out, "%{b:02X}").unwrap() }
        out
    })
}

fn matrix(xf: &DAffine3) -> String {
    let (m, t) = (xf.matrix3, xf.translation);
    let row = |i: usize| format!("{} {} {} {}", m.x_axis[i], m.y_axis[i], m.z_axis[i], t[i]);
    format!("<matrix>{} {} {} 0 0 0 1</matrix>", row(0), row(1), row(2))
}

/// A list of vectors and the accessor that describes it.
fn source(out: &mut String, id: &str, names: &str, values: &[f64]) {
    let (n, w) = (values.len(), names.len());
    write!(out, "<source id=\"{id}\"><float_array id=\"{id}-array\" count=\"{n}\">").unwrap();
    for (i, v) in values.iter().enumerate() {
        write!(out, "{}{v}", if i > 0 { " " } else { "" }).unwrap();
    }
    write!(out, "</float_array><technique_common><accessor source=\"#{id}-array\" count=\"{}\" stride=\"{w}\">", n / w).unwrap();
    names.chars().for_each(|c| write!(out, "<param name=\"{c}\" type=\"float\"/>").unwrap());
    out.push_str("</accessor></technique_common></source>\n");
}

/// `stem` is the file's name without its ending.
pub fn write(t: &Tree, stem: &str) -> Files {
    let mut coats = Coats::new(t.materials);
    let (mut geometry, mut uses, mut edged) = (String::new(), vec![], false);
    for (k, node) in t.nodes.iter().enumerate() {
        let m = node.model;
        let mut used: Vec<usize> = vec![];
        let edges = lines(node, true);
        let any = node.faces().next().is_some() || !edges.is_empty();
        if any {
            let (mut pos, mut at) = (vec![], BTreeMap::new());
            for (i, p) in m.verts() {
                at.insert(i, at.len());
                pos.extend(p.to_array());
            }
            let soft = smooth_normals(m);
            let (mut normals, mut uvs): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
            // Faces by paint, and apart if they have holes.
            let mut groups: BTreeMap<(usize, bool), (usize, String, String)> = BTreeMap::new();
            for (i, f, p, back) in node.faces().flat_map(|(i, f, p)| sides(p).map(move |(p, back)| (i, f, p, back))) {
                let c = coats.of(p);
                let out = if back { -1.0 } else { 1.0 };
                let (flat, first) = (normals.len() / 3, normals.len() / 3 + 1);
                normals.extend((f.n * out).to_array());
                let place = coats.list[c].texture.as_ref().map(|(t, _)| places(f, p, t));
                let mut own = first;
                let mut corners = |l: &[u32]| {
                    let mut s = String::new();
                    for k in 0..l.len() {
                        let v = l[if back { l.len() - 1 - k } else { k }];
                        let n = soft.get(&(i, v)).map_or(flat, |n: &DVec3| {
                            normals.extend((*n * out).to_array());
                            own += 1;
                            own - 1
                        });
                        write!(s, "{}{} {n}", if s.is_empty() { "" } else { " " }, at[&v]).unwrap();
                        if let Some(place) = &place {
                            let q: DVec2 = place(m.v(v));
                            write!(s, " {}", uvs.len() / 2).unwrap();
                            uvs.extend(q.to_array());
                        }
                    }
                    s
                };
                let loops: Vec<String> = f.loops.iter().map(|l| corners(l)).collect();
                let holes = loops.len() > 1;
                let g = groups.entry((c, holes)).or_default();
                g.0 += 1;
                if holes {
                    write!(g.2, "<ph><p>{}</p>", loops[0]).unwrap();
                    loops[1..].iter().for_each(|h| write!(g.2, "<h>{h}</h>").unwrap());
                    g.2.push_str("</ph>");
                } else {
                    write!(g.1, "{} ", f.loops[0].len()).unwrap();
                    write!(g.2, "{} ", loops[0]).unwrap();
                }
            }
            writeln!(geometry, "<geometry id=\"G{k}\" name=\"{}\"><mesh>", escape(node.name)).unwrap();
            source(&mut geometry, &format!("G{k}-position"), "XYZ", &pos);
            if !normals.is_empty() {
                source(&mut geometry, &format!("G{k}-normal"), "XYZ", &normals);
            }
            if !uvs.is_empty() {
                source(&mut geometry, &format!("G{k}-uv"), "ST", &uvs);
            }
            writeln!(geometry, "<vertices id=\"G{k}-vertex\"><input semantic=\"POSITION\" source=\"#G{k}-position\"/></vertices>").unwrap();
            for ((c, holes), (n, counts, list)) in groups {
                let kind = if holes { "polygons" } else { "polylist" };
                write!(geometry, "<{kind} count=\"{n}\" material=\"M{c}\"><input offset=\"0\" semantic=\"VERTEX\" source=\"#G{k}-vertex\"/><input offset=\"1\" semantic=\"NORMAL\" source=\"#G{k}-normal\"/>").unwrap();
                if coats.list[c].texture.is_some() {
                    write!(geometry, "<input offset=\"2\" semantic=\"TEXCOORD\" source=\"#G{k}-uv\" set=\"0\"/>").unwrap();
                }
                if holes {
                    geometry.push_str(&list);
                } else {
                    write!(geometry, "<vcount>{}</vcount><p>{}</p>", counts.trim_end(), list.trim_end()).unwrap();
                }
                writeln!(geometry, "</{kind}>").unwrap();
                if !used.contains(&c) {
                    used.push(c);
                }
            }
            if !edges.is_empty() {
                edged = true;
                let list: Vec<String> = edges.iter().map(|[a, b]| format!("{} {}", at[a], at[b])).collect();
                let (n, list) = (edges.len(), list.join(" "));
                writeln!(geometry, "<lines count=\"{n}\" material=\"edge\"><input offset=\"0\" semantic=\"VERTEX\" source=\"#G{k}-vertex\"/><p>{list}</p></lines>").unwrap();
            }
            geometry.push_str("</mesh></geometry>\n");
        }
        uses.push((any, used, !edges.is_empty()));
    }

    let content = |k: usize| {
        let mut s = String::new();
        let (any, used, lined) = &uses[k];
        if *any {
            write!(s, "<instance_geometry url=\"#G{k}\"><bind_material><technique_common>").unwrap();
            for c in used {
                write!(s, "<instance_material symbol=\"M{c}\" target=\"#M{c}\"><bind_vertex_input semantic=\"UVSET0\" input_semantic=\"TEXCOORD\" input_set=\"0\"/></instance_material>").unwrap();
            }
            if *lined {
                s.push_str("<instance_material symbol=\"edge\" target=\"#edge\"/>");
            }
            s.push_str("</technique_common></bind_material></instance_geometry>\n");
        }
        for (i, (c, xf)) in t.nodes[k].children.iter().enumerate() {
            let name = escape(t.nodes[*c].name);
            writeln!(s, "<node id=\"I{k}-{i}\" name=\"{name}\">{}<instance_node url=\"#N{c}\"/></node>", matrix(xf)).unwrap();
        }
        s
    };

    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<COLLADA xmlns=\"http://www.collada.org/2005/11/COLLADASchema\" version=\"1.4.1\">\n<asset><contributor><authoring_tool>sketch-down</authoring_tool></contributor><created>1970-01-01T00:00:00Z</created><modified>1970-01-01T00:00:00Z</modified><unit meter=\"1\" name=\"meter\"/><up_axis>Z_UP</up_axis></asset>\n");
    let pictures: Vec<_> = coats.list.iter().enumerate().filter_map(|(i, c)| Some((i, c.texture.as_ref()?))).collect();
    if !pictures.is_empty() {
        o.push_str("<library_images>\n");
        for (i, (_, file)) in pictures {
            writeln!(o, "<image id=\"P{i}\"><init_from>{}</init_from></image>", address(&format!("{stem}/{file}"))).unwrap();
        }
        o.push_str("</library_images>\n");
    }
    if !coats.list.is_empty() || edged {
        o.push_str("<library_materials>\n");
        for (i, c) in coats.list.iter().enumerate() {
            writeln!(o, "<material id=\"M{i}\" name=\"{}\"><instance_effect url=\"#E{i}\"/></material>", escape(&c.name)).unwrap();
        }
        if edged {
            o.push_str("<material id=\"edge\" name=\"edge_color000000255\"><instance_effect url=\"#edge-effect\"/></material>\n");
        }
        o.push_str("</library_materials>\n<library_effects>\n");
        for (i, c) in coats.list.iter().enumerate() {
            write!(o, "<effect id=\"E{i}\"><profile_COMMON>").unwrap();
            let diffuse = if c.texture.is_some() {
                write!(o, "<newparam sid=\"S{i}\"><surface type=\"2D\"><init_from>P{i}</init_from></surface></newparam><newparam sid=\"T{i}\"><sampler2D><source>S{i}</source></sampler2D></newparam>").unwrap();
                format!("<texture texture=\"T{i}\" texcoord=\"UVSET0\"/>")
            } else {
                let [r, g, b] = c.rgb.map(|x| x as f64 / 255.0);
                format!("<color>{r:.6} {g:.6} {b:.6} 1</color>")
            };
            write!(o, "<technique sid=\"COMMON\"><lambert><diffuse>{diffuse}</diffuse>").unwrap();
            if c.alpha < 1.0 {
                write!(o, "<transparent opaque=\"A_ONE\"><color>1 1 1 1</color></transparent><transparency><float>{:.4}</float></transparency>", c.alpha).unwrap();
            }
            o.push_str("</lambert></technique></profile_COMMON><extra><technique profile=\"GOOGLEEARTH\"><double_sided>1</double_sided></technique></extra></effect>\n");
        }
        if edged {
            o.push_str("<effect id=\"edge-effect\"><profile_COMMON><technique sid=\"COMMON\"><constant><transparent opaque=\"A_ONE\"><color>0 0 0 1</color></transparent><transparency><float>1</float></transparency></constant></technique></profile_COMMON></effect>\n");
        }
        o.push_str("</library_effects>\n");
    }
    if !geometry.is_empty() {
        write!(o, "<library_geometries>\n{geometry}</library_geometries>\n").unwrap();
    }
    if t.nodes.len() > 1 {
        o.push_str("<library_nodes>\n");
        for (k, node) in t.nodes.iter().enumerate().skip(1) {
            writeln!(o, "<node id=\"N{k}\" name=\"{}\">{}</node>", escape(node.name), content(k)).unwrap();
        }
        o.push_str("</library_nodes>\n");
    }
    write!(o, "<library_visual_scenes><visual_scene id=\"scene\"><node id=\"root\" name=\"SketchUp\">{}{}</node></visual_scene></library_visual_scenes>\n<scene><instance_visual_scene url=\"#scene\"/></scene>\n</COLLADA>\n", matrix(&t.at), content(0)).unwrap();
    debug_assert!(!mirrored(&t.at) || t.at.is_finite());
    Files { main: o.into_bytes(), beside: coats.pictures(stem) }
}
