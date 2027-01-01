//! Section planes in the document: each group has its own, one of them at most cutting.

use super::{Def, Doc, Inst, Look};
use crate::frame::usable;
use crate::geom::{Plane, EPS};
use crate::model::Model;
use crate::render::Item;
use crate::section::{Section, Sections, Shown, frame, slice};
use glam::{DAffine3, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

impl Look {
    /// What is inside a group with these sections is cut by the active one too.
    pub(super) fn cut(mut self, s: &Sections, xf: &DAffine3) -> Self {
        self.cuts.extend(s.cutting().map(|s| s.placed(xf)));
        self
    }
}

impl Doc {
    pub(super) fn sections_of(&self, def: usize) -> &Sections {
        if def == self.active() { &self.sections } else { &self.defs[def].sections }
    }
    fn free_section_id(&self) -> u32 {
        let all = self.defs.iter().map(|d| &d.sections).chain([&self.sections]);
        all.flat_map(|s| &s.list).map(|s| s.id).max().unwrap_or(0).saturating_add(1)
    }
    /// The same planes under numbers of their own, for a copy of a group.
    pub(super) fn renumbered(&self, s: &Sections) -> Sections {
        let first = self.free_section_id();
        let list = s.list.iter().zip(first..).map(|(s, id)| Section { id, ..s.clone() }).collect();
        Sections { list, active: s.active }
    }
    /// Adds a plane that cuts from now on; named with the lowest free number.
    pub fn add_section(&mut self, p: DVec3, n: DVec3, stem: &str) -> usize {
        let refs = self.refs();
        let used = (0..self.defs.len()).filter(|d| *d == 0 || refs[*d] > 0);
        let all: HashSet<&str> = used.flat_map(|d| &self.sections_of(d).list).map(|s| &s.name[..]).collect();
        let k = (1..).find(|k| !all.contains(&format!("{stem} {k}")[..])).unwrap_or(1);
        let s = Section { id: self.free_section_id(), name: format!("{stem} {k}"), symbol: k.to_string(), p, n: n.normalize(), hidden: 0, tag: 0 };
        self.sections.list.push(s);
        self.sections.active = Some(self.sections.list.len() - 1);
        self.sections.list.len() - 1
    }
    pub fn remove_sections(&mut self, which: &HashSet<u32>) {
        let on = self.sections.cutting().map(|s| s.id);
        let mut i = 0;
        self.sections.list.retain(|_| {
            i += 1;
            !which.contains(&(i - 1))
        });
        self.sections.active = on.and_then(|id| self.sections.list.iter().position(|s| s.id == id));
    }
    pub fn hide_sections(&mut self, which: &HashSet<u32>, stamp: u32) {
        for &i in which {
            self.sections.list.get_mut(i as usize).into_iter().for_each(|s| s.hidden = stamp);
        }
    }
    /// Copies planes, transformed and not cutting; returns where they are.
    pub fn copy_sections(&mut self, which: &HashSet<u32>, by: &DAffine3) -> Vec<u32> {
        let first = self.sections.list.len() as u32;
        let mut new = self.renumbered(&self.sections).list;
        let mut i = 0;
        new.retain(|_| {
            i += 1;
            which.contains(&(i - 1))
        });
        new.iter_mut().for_each(|s| s.transform(by));
        self.sections.list.extend(new);
        (first..self.sections.list.len() as u32).collect()
    }
    /// Refuses, changing nothing, when the transform leaves no direction.
    pub fn transform_sections(&mut self, which: &HashSet<u32>, by: &DAffine3) -> bool {
        if !usable(by) {
            return false;
        }
        for &i in which {
            self.sections.list.get_mut(i as usize).into_iter().for_each(|s| s.transform(by));
        }
        true
    }
    /// Dissolving a group leaves its planes; what cuts here already goes on doing so.
    pub(super) fn adopt_sections(&mut self, d: &Def, x: &Inst) {
        let mut new = self.renumbered(&d.sections).list;
        new.iter_mut().for_each(|s| {
            s.transform(&x.xf);
            s.tag = if s.tag > 0 { s.tag } else { x.tag };
        });
        self.sections.list.extend(new);
    }

    /// Numbers of the planes that cut, in all groups.
    pub fn cuts(&self) -> Vec<u32> {
        let refs = self.refs();
        let used = (0..self.defs.len()).filter(|d| *d == 0 || refs[*d] > 0);
        let mut v: Vec<u32> = used.filter_map(|d| self.sections_of(d).cutting()).map(|s| s.id).collect();
        v.sort_unstable();
        v
    }
    /// Makes these planes cut, and no others.
    pub fn set_cuts(&mut self, ids: &[u32]) {
        let on = |s: &Sections| s.list.iter().position(|s| ids.contains(&s.id));
        self.sections.active = on(&self.sections);
        for d in &mut self.defs {
            let new = on(&d.sections);
            if d.sections.active != new {
                Arc::make_mut(d).sections.active = new;
            }
        }
    }

    /// Every plane with a frame around what is in its group.
    pub fn planes(&self, hidden: bool) -> Vec<Shown> {
        let mut out = vec![];
        self.visit_planes(0, self.root, Some(&self.path), hidden, &mut out);
        out
    }
    /// `way` leads to the active group, if it is this one or inside it.
    fn visit_planes(&self, def: usize, xf: DAffine3, way: Option<&[usize]>, hidden: bool, out: &mut Vec<Shown>) {
        let s = self.sections_of(def);
        if !s.is_empty() {
            let b = self.def_bounds(def, DAffine3::IDENTITY);
            let corners: Vec<DVec3> =
                b.into_iter().flat_map(crate::camera::corners).map(|c| xf.transform_point3(c)).collect();
            for (i, x) in s.list.iter().enumerate().filter(|(_, x)| (hidden || x.hidden == 0) && self.tags.shows(x.tag)) {
                let (pl, here) = (x.placed(&xf), [xf.transform_point3(x.p)]);
                out.push(Shown {
                    item: if way == Some(&[]) { Item::Section(i as u32) } else { Item::Outside },
                    corners: frame(&pl, if corners.is_empty() { &here } else { &corners }),
                    pl,
                    symbol: x.symbol.clone(),
                    cutting: s.active == Some(i),
                    ghost: x.hidden > 0,
                });
            }
        }
        for (i, x) in self.parts(def).1.iter().enumerate().filter(|(_, x)| (hidden || x.hidden == 0) && self.tags.shows(x.tag)) {
            let way = way.and_then(|w| w.split_first()).filter(|(k, _)| **k == i).map(|(_, rest)| rest);
            self.visit_planes(x.def, xf * x.xf, way, hidden, out);
        }
    }

    /// Draws what plane `i` cuts through into a new group: the lines, and faces where they close.
    pub fn group_from_slice(&mut self, i: usize, stem: &str) -> Option<usize> {
        let s = self.sections.list.get(i)?;
        let pl = Plane::new(s.p, s.n);
        // Other groups inside may be cut by planes of their own, which do not matter here.
        let mut segs = vec![];
        let (model, insts) = (&self.model, &self.insts);
        segs.extend(slice(model, &DAffine3::IDENTITY, &pl));
        for x in insts.iter().filter(|x| x.hidden == 0 && self.tags.shows(x.tag)) {
            self.visit(x.def, x.xf, &mut |m, xf| segs.extend(slice(m, &xf, &pl)));
        }
        let flat = |p: DVec3| p - pl.n * pl.dist(p);
        segs.retain(|(a, b)| a.distance(*b) > 2.0 * EPS);
        if segs.is_empty() {
            return None;
        }
        let mut drawn = Model::default();
        drawn.draw(&segs.iter().map(|(a, b)| (flat(*a), flat(*b))).collect::<Vec<_>>(), false);
        // Drawn by itself first, it does not stick to what is here.
        let low = drawn.bounds()?.0;
        let all = drawn.verts().map(|v| v.0).collect();
        drawn.translate(&all, -low);
        let name = self.next_name(stem);
        self.defs.push(Arc::new(Def { name, model: drawn, ..Def::default() }));
        self.insts.push(Inst::new(self.defs.len() - 1, DAffine3::from_translation(low)));
        Some(self.insts.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add_box, grouped, set, shift};
    use super::*;
    use crate::page::Page;
    use glam::dvec3;

    fn planes(d: &Doc) -> Vec<Vec<Plane>> {
        let mut v = vec![];
        d.visit_rest(&mut |_, _, _, look| v.push(look.cuts));
        v
    }

    #[test]
    fn a_group_is_cut_by_its_own_plane_and_those_around_it() {
        let mut d = grouped(false);
        d.transform_insts(&set([0]), &DAffine3::from_scale(dvec3(-2., 1., 1.)));
        d.add_section(dvec3(0., 0., 0.5), DVec3::Z, "S");
        d.enter(0);
        // Outside, only the scene's plane.
        let id = d.sections.list.len();
        assert_eq!(id, 0, "each group has its own planes");
        d.add_section(dvec3(0.25, 0., 0.), DVec3::X, "S");
        assert_eq!(d.sections.list[0].name, "S 2");
        let own = d.look().cuts;
        assert_eq!(own.len(), 2);
        assert!((own[0].n - DVec3::Z).length() < 1e-12);
        // Mirrored with the group: local x = 0.25 is at -2 - 0.5.
        assert!((own[1].n + DVec3::X).length() < 1e-12 && own[1].contains(dvec3(-2.5, 7., 7.)));
        assert_eq!(planes(&d).iter().map(Vec::len).collect::<Vec<_>>(), [1]);
        d.exit();
        assert_eq!(d.look().cuts.len(), 1);
        assert_eq!(planes(&d).iter().map(Vec::len).collect::<Vec<_>>(), [2]);
        assert_eq!(d.cuts(), [1, 2]);
        let all = d.planes(false);
        assert_eq!(all.iter().map(|s| s.item).collect::<Vec<_>>(), [Item::Section(0), Item::Outside]);
        for s in &all {
            assert!(s.corners.iter().all(|c| s.pl.contains(*c)));
        }
    }

    #[test]
    fn planes_are_saved_and_old_files_have_none() {
        let mut d = grouped(false);
        d.add_section(DVec3::Z, DVec3::Z, "S");
        d.enter(0);
        d.add_section(DVec3::X, DVec3::X, "S");
        d.sections.active = None;
        let page = Page { cuts: Some(vec![1]), ..Page::default() };
        d.pages = Arc::new(vec![page]);
        let b = Doc::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!((b.sections.list.len(), b.sections.active), (1, Some(0)));
        assert_eq!(b.defs[1].sections, d.sections);
        assert_eq!(b.pages[0].cuts, Some(vec![1]));
        assert!(!grouped(false).to_json().unwrap().contains("sections"));
        // A part that cannot be read does not take the file with it.
        let broken = d.to_json().unwrap().replace("\"symbol\"", "\"cymbal\"");
        assert!(Doc::from_json(&broken).unwrap().sections.is_empty());
    }

    #[test]
    fn copies_have_planes_of_their_own() {
        let mut d = grouped(false);
        d.enter(0);
        d.add_section(DVec3::Z * 0.5, DVec3::Z, "S");
        d.exit();
        d.copy_insts(&set([0]), &shift(5.));
        let clip = d.copy(&set([]), &set([]), &set([0]));
        d.enter(1);
        d.exit();
        assert_eq!(d.cuts(), [1, 2]);
        d.set_cuts(&[2, 99]);
        assert_eq!(d.cuts(), [2]);
        d.paste(&clip, &shift(10.)).unwrap();
        d.enter(2);
        assert_eq!(d.sections.list[0].id, 3);
        d.exit();
        // Dissolved, the plane stays where it was, without taking over.
        d.add_section(DVec3::ZERO, DVec3::X, "T");
        d.explode(&set([1]));
        assert_eq!((d.sections.list.len(), d.sections.active), (2, Some(0)));
        assert!(d.sections.list[1].p.distance(dvec3(6., 0., 0.5)) < 1e-12);
        d.remove_sections(&set([1]));
        assert_eq!((d.sections.list.len(), d.sections.active), (1, Some(0)));
        d.remove_sections(&set([0]));
        assert_eq!(d.sections, Sections::default());
    }

    #[test]
    fn a_slice_becomes_a_group() {
        let mut d = grouped(false);
        d.transform_insts(&set([0]), &DAffine3::from_axis_angle(DVec3::Z, 0.3));
        add_box(&mut d, 4.0);
        let i = d.add_section(dvec3(0., 0., 0.5), DVec3::Z, "S");
        let (faces, volume) = (d.model.faces().count(), d.model.volume());
        let g = d.group_from_slice(i, "Slice").unwrap();
        assert_eq!((d.model.faces().count(), d.model.volume()), (faces, volume));
        d.enter(g);
        assert_eq!((d.model.faces().count(), d.model.edges().count()), (2, 8));
        let area: f64 = d.model.faces().map(|(_, f)| d.model.area(f)).sum();
        assert!((area - 2.0).abs() < 1e-9);
        d.exit();
        // Nothing there to cut.
        let i = d.add_section(DVec3::Z * 9., DVec3::Z, "S");
        assert_eq!(d.group_from_slice(i, "Slice"), None);
    }
}
