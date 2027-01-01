//! The document as a tree of definitions, for writing it in other formats and for
//! building one from what was read.

use super::{Def, Doc, Id, Inst, Look};
use crate::frame::usable;
use crate::material::{Materials, Paint};
use crate::model::{Face, Model};
use glam::DAffine3;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A definition as it looks from one kind of place: unpainted faces take the paint around them.
pub struct Node<'a> {
    pub name: &'a str,
    pub model: &'a Model,
    /// Shows on unpainted faces.
    pub base: Option<Paint>,
    /// Numbers of other nodes and where they are placed.
    pub children: Vec<(usize, DAffine3)>,
}

impl<'a> Node<'a> {
    /// Visible faces with their number and what they are painted with.
    pub fn faces(&self) -> impl Iterator<Item = (u32, &'a Face, Option<Paint>)> + use<'a> {
        let base = self.base;
        self.model.faces().filter(|(_, f)| f.hidden == 0).map(move |(i, f)| (i, f, f.color.or(base)))
    }
}

/// What is visible in a document. Node 0 is the scene.
pub struct Tree<'a> {
    pub nodes: Vec<Node<'a>>,
    /// Places the scene in the world.
    pub at: DAffine3,
    pub materials: &'a Materials,
}

impl Doc {
    pub fn tree<'a>(&'a self) -> Tree<'a> {
        let mut nodes: Vec<Node<'a>> = vec![];
        let mut known: HashMap<(usize, String), usize> = HashMap::new();
        let mut todo = vec![];
        let mut node = |d: usize, look: Look, nodes: &mut Vec<Node<'a>>, todo: &mut Vec<(usize, usize, Look)>| {
            // Equal paints have equal text, and a paint cannot be hashed as it is.
            *known.entry((d, format!("{:?}", look.color))).or_insert_with(|| {
                todo.push((nodes.len(), d, look));
                nodes.push(Node { name: self.name(d), model: self.parts(d).0, base: look.color, children: vec![] });
                nodes.len() - 1
            })
        };
        node(0, Look::default(), &mut nodes, &mut todo);
        while let Some((i, d, look)) = todo.pop() {
            for x in self.parts(d).1.iter().filter(|x| x.hidden == 0) {
                let child = node(x.def, look.within(x), &mut nodes, &mut todo);
                nodes[i].children.push((child, x.xf));
            }
        }
        Tree { nodes, at: DAffine3::IDENTITY, materials: &self.materials }
    }

    /// Builds a document from definitions, the first of which is the scene. References to
    /// definitions that do not exist or would contain themselves are left out.
    pub fn assemble(parts: Vec<NewDef>, materials: Materials) -> Self {
        let n = parts.len();
        // Depth of each definition, so that only deeper ones are referred to.
        let mut kept: Vec<Vec<(usize, DAffine3)>> = parts.iter().map(|p| p.insts.iter().copied().filter(|i| i.0 > 0 && i.0 < n && usable(&i.1)).collect()).collect();
        break_cycles(&mut kept);
        let mut defs: Vec<Arc<Def>> = vec![];
        for (p, insts) in parts.into_iter().zip(kept) {
            let insts = insts.into_iter().map(|(d, xf)| Inst::new(d, xf)).collect();
            defs.push(Arc::new(Def { name: p.name, component: p.component, model: p.model, insts, id: Id::default() }));
        }
        let mut doc = Self { defs, materials: Arc::new(materials), ..Self::default() };
        if doc.defs.is_empty() {
            doc.defs.push(Arc::default());
        }
        doc.check_out();
        doc
    }
    /// Puts all of another document here as one group and returns its number.
    pub fn bring_in(&mut self, from: Self, name: &str) -> u32 {
        let (first, refs) = (self.defs.len(), self.refs());
        let mut taken: HashSet<String> = self.defs.iter().zip(refs).filter(|(_, r)| *r > 0).map(|(d, _)| d.name.clone()).collect();
        self.adopt_materials(&from);
        for i in 0..from.defs.len() {
            let (model, insts) = from.parts(i);
            let stem = if i == 0 { name } else { &from.defs[i].name[..] };
            let insts = insts.iter().map(|x| Inst { def: x.def + first, ..*x }).collect();
            let def = Def { name: free(stem, &mut taken), component: from.defs[i].component, model: model.clone(), insts, id: Id::default() };
            self.defs.push(Arc::new(def));
        }
        self.insts.push(Inst::new(first, DAffine3::IDENTITY));
        self.insts.len() as u32 - 1
    }
    /// How many definitions, instances, faces and edges there are in all.
    #[cfg(test)]
    pub fn tally(&self) -> [usize; 4] {
        let refs = self.refs();
        let live = (0..self.defs.len()).filter(|&d| d == 0 || refs[d] > 0);
        live.fold([0; 4], |n, d| {
            let (m, i) = self.parts(d);
            [n[0] + 1, n[1] + i.len(), n[2] + m.faces().count(), n[3] + m.edges().count()]
        })
    }
}

pub struct NewDef {
    pub name: String,
    pub component: bool,
    pub model: Model,
    pub insts: Vec<(usize, DAffine3)>,
}

/// The name, with a number behind it if it is taken already.
fn free(stem: &str, taken: &mut HashSet<String>) -> String {
    let stem = if stem.trim().is_empty() { "Parça" } else { stem };
    let mut name = stem.to_owned();
    for i in taken.len().. {
        if taken.insert(name.clone()) {
            break;
        }
        name = format!("{stem} #{i}");
    }
    name
}

/// Removes references that lead back to where they came from.
fn break_cycles(kept: &mut [Vec<(usize, DAffine3)>]) {
    let mut done: HashSet<usize> = HashSet::new();
    for start in 0..kept.len() {
        // A walk with an explicit stack: files decide how deep it goes.
        let mut stack = vec![(start, 0)];
        let mut open = HashSet::from([start]);
        if done.contains(&start) {
            continue;
        }
        while let Some(&mut (d, ref mut next)) = stack.last_mut() {
            let Some(&(c, _)) = kept[d].get(*next) else {
                stack.pop();
                open.remove(&d);
                done.insert(d);
                continue;
            };
            if open.contains(&c) {
                kept[d].remove(*next);
                continue;
            }
            *next += 1;
            if !done.contains(&c) {
                open.insert(c);
                stack.push((c, 0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{grouped, shift};
    use super::*;

    #[test]
    fn a_shared_definition_appears_once_for_each_colour_around_it() {
        let mut d = grouped(true);
        let i = d.insts[0];
        d.insts.push(Inst { xf: shift(3.), ..i });
        d.insts.push(Inst { xf: shift(6.), color: Some([9, 9, 9].into()), ..i });
        d.insts.push(Inst { xf: shift(9.), hidden: 1, ..i });
        let t = d.tree();
        assert_eq!(t.nodes.len(), 3);
        assert_eq!(t.nodes[0].children.len(), 3);
        assert_eq!(t.nodes[0].children[0].0, t.nodes[0].children[1].0);
        assert_eq!(t.nodes[t.nodes[0].children[2].0].base, Some([9, 9, 9].into()));
    }

    #[test]
    fn definitions_that_contain_themselves_are_cut_open() {
        let part = |insts: &[usize]| NewDef {
            name: String::new(),
            component: true,
            model: Model::default(),
            insts: insts.iter().map(|&i| (i, shift(1.))).collect(),
        };
        let d = Doc::assemble(vec![part(&[1, 2, 7, 0]), part(&[2, 1]), part(&[1, 3]), part(&[])], Materials::default());
        assert!(Doc::from_json(&d.to_json().unwrap()).is_ok());
        assert_eq!(d.tally()[1], 4);
        assert!(Doc::assemble(vec![], Materials::default()).is_empty());
    }
}
