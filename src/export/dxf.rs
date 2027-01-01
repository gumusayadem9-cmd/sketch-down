//! DXF in the R12 form every CAD program reads: faces as `3DFACE` with the edges that are
//! not drawn marked as such, single edges as `LINE`, one layer for each group.

use super::{ascii, convex, lines, placed, triangles};
use crate::doc::Tree;
use crate::frame::mirrored;
use crate::units::Unit;
use glam::DVec3;
use std::collections::HashMap;
use std::fmt::Write;

pub fn write(t: &Tree, unit: Unit) -> Vec<u8> {
    let (code, k) = match unit {
        Unit::M => (6, 1.0),
        Unit::Cm => (5, 100.0),
        Unit::Mm => (4, 1000.0),
        Unit::Ft => (2, 1.0 / Unit::Ft.scale()),
        Unit::In => (1, 1.0 / Unit::In.scale()),
    };
    let mut layers: Vec<String> = vec!["0".into()];
    let mut body = String::new();
    placed(t, &mut |node, xf, group| {
        let m = node.model;
        if m.is_empty() {
            return;
        }
        let layer = if group.is_empty() { "0".into() } else { ascii(group).to_uppercase() };
        if !layers.contains(&layer) {
            layers.push(layer.clone());
        }
        let at = |v: u32| xf.transform_point3(m.v(v)) * k;
        let drawn: HashMap<(u32, u32), bool> = m.edges().map(|(_, e)| ((e.a.min(e.b), e.a.max(e.b)), node.draws(e))).collect();
        let hidden = |a: u32, b: u32| !drawn.get(&(a.min(b), a.max(b))).copied().unwrap_or(false);
        for (_, f, _) in node.faces() {
            let parts: Vec<Vec<u32>> = if f.loops[0].len() == 4 && convex(m, f) {
                let mut l = f.loops[0].clone();
                if mirrored(&xf) {
                    l.reverse();
                }
                vec![l]
            } else {
                triangles(m, f, mirrored(&xf)).iter().map(|t| t.to_vec()).collect()
            };
            for l in parts {
                write!(body, "0\n3DFACE\n8\n{layer}\n").unwrap();
                // Of a triangle the last corner is given twice.
                for i in 0..4 {
                    point(&mut body, i as i32, at(l[i.min(l.len() - 1)]));
                }
                let n = l.len();
                let mut bits = (0..n).filter(|&i| hidden(l[i], l[(i + 1) % n])).fold(0, |b, i| b | 1 << i);
                if n == 3 {
                    // The third edge of a triangle is the one from the repeated corner back to the first.
                    bits = bits & 3 | (bits & 4) << 1;
                }
                if bits > 0 {
                    write!(body, "70\n{bits}\n").unwrap();
                }
            }
        }
        for [a, b] in lines(node, false) {
            write!(body, "0\nLINE\n8\n{layer}\n").unwrap();
            point(&mut body, 0, at(a));
            point(&mut body, 1, at(b));
        }
    });
    let mut o = format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n{code}\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n");
    write!(o, "0\nTABLE\n2\nLTYPE\n70\n1\n0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0.0\n0\nENDTAB\n").unwrap();
    write!(o, "0\nTABLE\n2\nLAYER\n70\n{}\n", layers.len()).unwrap();
    for l in &layers {
        write!(o, "0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n").unwrap();
    }
    write!(o, "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n").unwrap();
    o.into_bytes()
}

fn point(out: &mut String, i: i32, p: DVec3) {
    for (k, v) in p.to_array().into_iter().enumerate() {
        // Without this a zero may be written as "-0".
        let v = if v.abs() < 1e-9 { 0.0 } else { v };
        write!(out, "{}\n{v:?}\n", 10 * (k as i32 + 1) + i).unwrap();
    }
}
