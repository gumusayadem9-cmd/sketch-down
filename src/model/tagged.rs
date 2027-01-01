//! Tags of edges and faces, welded vertices, and changing the coordinates a model is expressed in.

use super::{Edge, Model};
use glam::{DAffine3, DVec3};
use std::collections::{HashMap, HashSet};

impl Model {
    /// Gives edges the visibility and tag of another one.
    pub(super) fn mark_edges(&mut self, ids: impl IntoIterator<Item = u32>, like: &Edge) {
        for i in ids {
            if let Some(e) = self.edges.get_mut(i as usize) {
                (e.hidden, e.tag) = (like.hidden, like.tag);
            }
        }
    }
    pub fn set_tag(&mut self, faces: &HashSet<u32>, edges: &HashSet<u32>, tag: u32) {
        for &i in faces {
            self.faces.get_mut(i as usize).into_iter().for_each(|f| f.tag = tag);
        }
        for &i in edges {
            self.edges.get_mut(i as usize).into_iter().for_each(|e| e.tag = tag);
        }
    }
    /// Hides these and shows all others.
    pub fn hide_only(&mut self, edges: &HashSet<u32>, faces: &HashSet<u32>) {
        let set = |hidden: &mut u32, on: bool| *hidden = if on { (*hidden).max(1) } else { 0 };
        self.edges.change(|i, e| (e.hidden > 0) != edges.contains(&i), |i, e| set(&mut e.hidden, edges.contains(&i)));
        self.faces.change(|i, f| (f.hidden > 0) != faces.contains(&i), |i, f| set(&mut f.hidden, faces.contains(&i)));
    }
    /// Replaces every tag in use. Returns whether that changed anything.
    pub fn retag(&mut self, new: impl Fn(u32) -> u32) -> bool {
        let before = (self.edges.stamp(), self.faces.stamp());
        self.edges.change(|_, e| e.tag > 0 && new(e.tag) != e.tag, |_, e| e.tag = new(e.tag));
        self.faces.change(|_, f| f.tag > 0 && new(f.tag) != f.tag, |_, f| f.tag = new(f.tag));
        before != (self.edges.stamp(), self.faces.stamp())
    }
    /// Gives a tag to everything that has none.
    pub fn tag_untagged(&mut self, tag: u32) {
        self.edges.change(|_, e| e.tag == 0, |_, e| e.tag = tag);
        self.faces.change(|_, f| f.tag == 0, |_, f| f.tag = tag);
    }
    pub fn tags(&self) -> HashSet<u32> {
        self.edges().map(|(_, e)| e.tag).chain(self.faces().map(|(_, f)| f.tag)).filter(|t| *t > 0).collect()
    }

    pub fn has_vertex(&self, v: u32) -> bool {
        self.verts.get(v as usize).is_some()
    }
    /// Vertices that were welded to others since this was asked last, and those.
    pub fn take_welded(&mut self) -> HashMap<u32, u32> {
        std::mem::take(&mut self.welded)
    }

    /// Expresses the same geometry in other coordinates. Unlike `transform` this only
    /// renames places, so nothing is welded or joined; `xf` turns and shifts, no more.
    pub fn recoordinate(&mut self, xf: &DAffine3) {
        // Turning back and forth must not leave 1.9999999999999998 behind.
        let tidy = |p: DVec3| (p * 1e11).round() / 1e11;
        self.verts.change(|_, _| true, |_, p| *p = tidy(xf.transform_point3(*p)));
        self.faces.change(
            |_, _| true,
            |_, f| {
                f.n = xf.transform_vector3(f.n).normalize();
                f.color = f.color.map(|c| Some(c.moved(xf)));
            },
        );
    }
}
