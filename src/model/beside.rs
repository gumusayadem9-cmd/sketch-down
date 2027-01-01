//! Which faces there are beside each edge. Nearly every operation asks for that, so the
//! answer is kept until edges or faces change, and copies of a model inherit it.

use super::{Face, Model};
use crate::quick::{Map, Marks};
use std::ops::Index;
use std::sync::{Arc, Mutex, OnceLock};

/// Faces using each edge, in ascending order; an edge counts as known when it has any.
#[derive(Debug, Default)]
pub struct Beside {
    /// Where the faces of each edge begin.
    start: Vec<u32>,
    faces: Vec<u32>,
    /// For each of `faces` whether its contour runs from the lower corner of the edge to the higher one.
    forward: Vec<bool>,
    closed: OnceLock<Marks>,
}

impl Beside {
    fn new(m: &Model) -> Self {
        let mut start = vec![0u32; m.edges.len() + 1];
        let mut sides = Vec::with_capacity(m.edges.len() * 2);
        for (i, f) in m.faces() {
            for l in &f.loops {
                for k in 0..l.len() {
                    let (a, b) = (l[k], l[(k + 1) % l.len()]);
                    let Some(&e) = m.lookup.get(&super::key(a, b)) else { continue };
                    start[e as usize + 1] += 1;
                    sides.push((e, i, a < b));
                }
            }
        }
        for k in 1..start.len() {
            start[k] += start[k - 1];
        }
        let mut next = start.clone();
        let (mut faces, mut forward) = (vec![0; sides.len()], vec![false; sides.len()]);
        for (e, f, up) in sides {
            let at = &mut next[e as usize];
            (faces[*at as usize], forward[*at as usize]) = (f, up);
            *at += 1;
        }
        Self { start, faces, forward, closed: OnceLock::new() }
    }
    fn of(&self, e: u32) -> &[u32] {
        match self.start.get(e as usize..) {
            Some(&[a, b, ..]) => &self.faces[a as usize..b as usize],
            _ => &[],
        }
    }
    /// The faces beside an edge, and whether their contours run the way the edge does.
    pub fn sides<'a>(&'a self, i: u32, e: &super::Edge) -> impl Iterator<Item = (u32, bool)> + use<'a> {
        let at = self.start[i as usize] as usize..self.start[i as usize + 1] as usize;
        let up = e.a < e.b;
        self.faces[at.clone()].iter().zip(&self.forward[at]).map(move |(f, d)| (*f, *d == up))
    }
    /// A face that runs along the edge twice counts twice.
    pub fn count(&self, e: u32) -> usize {
        self.of(e).len()
    }
    /// The most faces beside any edge.
    pub fn most(&self) -> usize {
        self.start.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0) as usize
    }
    pub fn get(&self, e: &u32) -> Option<&[u32]> {
        Some(self.of(*e)).filter(|f| !f.is_empty())
    }
    pub fn contains_key(&self, e: &u32) -> bool {
        self.count(*e) > 0
    }
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
    /// Edges that have faces, with those.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &[u32])> {
        (0..self.start.len() as u32).map(|e| (e, self.of(e))).filter(|x| !x.1.is_empty())
    }
}

impl Index<&u32> for Beside {
    type Output = [u32];
    fn index(&self, e: &u32) -> &[u32] {
        self.of(*e)
    }
}

/// The last answer, and what the edges and faces were when it was given.
#[derive(Debug, Default)]
pub struct Kept(Mutex<Option<([u64; 2], Arc<Beside>)>>);

impl Clone for Kept {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().ok().and_then(|k| k.clone())))
    }
}

impl Model {
    /// Drops what can be worked out again.
    pub fn forget(&mut self) {
        self.beside = Kept::default();
    }
    /// Faces using each edge.
    pub fn edge_faces(&self) -> Arc<Beside> {
        let now = [self.edges.stamp(), self.faces.stamp()];
        let Ok(mut kept) = self.beside.0.lock() else { return Arc::new(Beside::new(self)) };
        match &*kept {
            Some((then, b)) if *then == now => b.clone(),
            _ => {
                let b = Arc::new(Beside::new(self));
                *kept = Some((now, b.clone()));
                b
            }
        }
    }
    /// The same for a few edges, in the middle of work that would make the whole table useless at once.
    pub(super) fn faces_beside(&self, edges: &[u32]) -> Map<u32, Vec<u32>> {
        let mut out: Map<u32, Vec<u32>> = edges.iter().map(|e| (*e, vec![])).collect();
        let ends: Vec<u32> = edges.iter().filter_map(|e| self.edge(*e)).flat_map(|e| [e.a, e.b]).collect();
        let ends = Marks::of(self.verts.len(), &ends);
        for (i, f) in self.faces() {
            for l in &f.loops {
                for k in 0..l.len() {
                    let (a, b) = (l[k], l[(k + 1) % l.len()]);
                    if ends.contains(&a)
                        && ends.contains(&b)
                        && let Some(fs) = self.lookup.get(&super::key(a, b)).and_then(|e| out.get_mut(e))
                    {
                        fs.push(i);
                    }
                }
            }
        }
        out
    }
    /// Faces of closed shells: what is left after repeatedly removing faces with a free edge.
    pub(super) fn closed_faces(&self) -> Marks {
        let ef = self.edge_faces();
        ef.closed.get_or_init(|| self.close(&ef)).clone()
    }
    fn close(&self, ef: &Beside) -> Marks {
        let mut left = Marks::of(self.faces.len(), &self.faces().map(|f| f.0).collect::<Vec<_>>());
        let mut uses: Vec<u32> = (0..self.edges.len() as u32).map(|e| ef.count(e) as u32).collect();
        let mut todo: Vec<u32> = (0..uses.len()).filter(|&e| uses[e] == 1).map(|e| ef.of(e as u32)[0]).collect();
        while let Some(i) = todo.pop() {
            if !left.remove(i) {
                continue;
            }
            for e in self.edges_of_face(i) {
                uses[e as usize] -= 1;
                if uses[e as usize] == 1 {
                    todo.extend(ef.of(e).iter().filter(|f| left.contains(f)));
                }
            }
        }
        left
    }
    /// Edges of a face, those it runs along twice twice.
    pub(super) fn face_edges<'a>(&'a self, f: &'a Face) -> impl Iterator<Item = u32> + 'a {
        f.loops.iter().flat_map(move |l| {
            (0..l.len()).filter_map(move |i| self.lookup.get(&super::key(l[i], l[(i + 1) % l.len()])).copied())
        })
    }
}
