//! A model put together from finished parts, as read from another program's file.

use super::{Edge, Face, Model, key};
use crate::material::Paint;
use glam::DVec3;

/// An edge between two vertices by number.
pub struct NewEdge {
    pub ends: [u32; 2],
    pub soft: bool,
    /// Edges with the same number above 0 are one curve.
    pub curve: u32,
}
pub struct NewFace {
    /// Outer contour first, counter-clockwise about the normal, then holes.
    pub loops: Vec<Vec<u32>>,
    pub n: DVec3,
    pub color: Option<Paint>,
}

impl Model {
    /// Every side of a face must be among the edges. Vertices must already be apart from each other.
    pub fn assemble(verts: Vec<DVec3>, edges: Vec<NewEdge>, faces: Vec<NewFace>) -> Result<Self, String> {
        let mut seen = std::collections::HashSet::new();
        let edges = edges.into_iter().filter(|e| seen.insert(key(e.ends[0], e.ends[1])));
        let m = Self {
            verts: verts.into_iter().map(Some).collect(),
            edges: edges.map(|e| Some(Edge { a: e.ends[0], b: e.ends[1], soft: e.soft, curve: e.curve > 0, group: e.curve, hidden: 0, tag: 0 })).collect(),
            faces: faces.into_iter().map(|f| Some(Face { loops: f.loops, n: f.n, color: f.color, hidden: 0, tag: 0 })).collect(),
            ..Self::default()
        };
        let mut m = m.validated()?;
        m.sweep_orphans();
        Ok(m)
    }
}
