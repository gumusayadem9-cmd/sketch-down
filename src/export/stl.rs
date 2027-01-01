//! Binary STL in millimetres, the unit slicers assume.

use super::world_triangles;
use crate::doc::Tree;

pub fn write(t: &Tree) -> Vec<u8> {
    let tris = world_triangles(t);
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
