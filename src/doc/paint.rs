//! Painting and the document's materials.

use super::Doc;
use crate::look::Rgb;
use crate::material::{Id, Material, Paint, Paints, Uv, stock};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

impl Doc {
    /// A material of this document, or a ready-made one that was not used yet.
    pub fn material(&self, id: Id) -> Option<&Arc<Material>> {
        self.materials.get(id).or_else(|| stock::get(id))
    }
    pub(super) fn textured(&self, p: Paint) -> bool {
        p.id().and_then(|id| self.material(id)).is_some_and(|m| m.texture.is_some())
    }
    /// Adds a material that is about to be used.
    pub fn bring(&mut self, p: Paint) {
        if let Some(id) = p.id()
            && self.materials.get(id).is_none()
            && let Some(m) = stock::get(id)
        {
            Arc::make_mut(&mut self.materials).add(m.clone());
        }
    }
    /// Paints faces of the active model on both sides.
    #[cfg(test)]
    pub fn paint_faces(&mut self, faces: &HashSet<u32>, paint: Option<Paint>, from: Option<(u32, Uv)>) {
        for back in [false, true] {
            self.paint_sides(&faces.iter().map(|f| (*f, back)).collect(), paint, from);
        }
    }
    /// Paints one side of faces of the active model, the back of those with `true`; a
    /// picture continues the one on the face `from`.
    pub fn paint_sides(&mut self, faces: &HashMap<u32, bool>, paint: Option<Paint>, from: Option<(u32, Uv)>) {
        match paint {
            Some(p) if self.textured(p) => {
                self.bring(p);
                self.model.paper(faces, p.bare(), from);
            }
            _ => {
                paint.into_iter().for_each(|p| self.bring(p));
                faces.iter().for_each(|(&f, &back)| self.model.paint_side(f, back, paint.map(Paint::bare)));
            }
        }
    }
    /// Gives the pictures in a model that are not placed yet the place they have now.
    pub(super) fn pinned(&self, m: &mut crate::model::Model) {
        m.pin(|p| self.textured(p));
    }
    /// Paints in use and how many faces and groups have each, in the order of the materials.
    pub fn paints(&self) -> Vec<(Paint, usize)> {
        let refs = self.refs();
        let mut n: HashMap<Result<Id, Rgb>, usize> = HashMap::new();
        for d in (0..self.defs.len()).filter(|&d| d == 0 || refs[d] > 0) {
            let (m, insts) = self.parts(d);
            let paints = m.faces().flat_map(|f| same_once(f.1.color)).chain(insts.iter().filter_map(|i| i.color));
            paints.for_each(|p| {
                let key = if let Paint::Plain(c) = p { Err(c) } else { p.id().ok_or([0; 3]) };
                *n.entry(key).or_default() += 1;
            });
        }
        let mut v: Vec<_> = n.into_iter().collect();
        v.sort_by_key(|(p, _)| match *p {
            Err(c) => (usize::MAX, c),
            Ok(id) => (self.materials.index(id).unwrap_or(usize::MAX - 1), [0; 3]),
        });
        v.into_iter().map(|(p, n)| (p.map_or_else(Paint::Plain, Paint::of), n)).collect()
    }
    /// Replaces a paint everywhere in the document, keeping where pictures lie.
    pub fn repaint(&mut self, from: Paint, to: Option<Paint>) {
        let new = |p: Paint| match (p.bare() == from.bare(), to) {
            (false, _) => Some(p),
            (true, Some(to)) => Some(p.uv().map_or(to, |uv| to.placed(uv))),
            (true, None) => None,
        };
        to.into_iter().for_each(|p| self.bring(p));
        self.model.repaint(new);
        self.insts.iter_mut().for_each(|i| i.color = i.color.and_then(new));
        let has = |c: Option<Paint>| c.is_some_and(|c| c.bare() == from.bare());
        for d in &mut self.defs {
            if d.model.faces().any(|f| f.1.color.any().any(|c| has(Some(c)))) || d.insts.iter().any(|i| has(i.color)) {
                let d = Arc::make_mut(d);
                d.model.repaint(new);
                d.insts.iter_mut().for_each(|i| i.color = i.color.and_then(new));
            }
        }
    }
    pub fn change_material(&mut self, id: Id, f: impl FnOnce(&mut Material)) {
        self.bring(Paint::of(id));
        Arc::make_mut(&mut self.materials).change(id, f);
    }
    /// Takes a material away; what had it is unpainted.
    pub fn drop_material(&mut self, id: Id) {
        self.repaint(Paint::of(id), None);
        Arc::make_mut(&mut self.materials).retain(|m| m.id != id);
    }
    pub fn drop_unused_materials(&mut self) {
        let used: HashSet<Id> = self.paints().iter().filter_map(|p| p.0.id()).collect();
        Arc::make_mut(&mut self.materials).retain(|m| used.contains(&m.id));
    }
    /// The materials `other` uses, as far as they are missing here.
    pub(super) fn adopt_materials(&mut self, other: &Doc) {
        for m in other.paints().iter().filter_map(|p| other.materials.get(p.0.id()?)) {
            if self.materials.get(m.id).is_none() {
                Arc::make_mut(&mut self.materials).add(m.clone());
            }
        }
    }
}

/// The paints of a face; one that shows on both sides counts once.
fn same_once(c: Paints) -> impl Iterator<Item = Paint> {
    c.front.into_iter().chain(c.back.filter(|b| c.front.is_none_or(|f| f.bare() != b.bare())))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{add_box, grouped, set, shift};
    use super::*;

    #[test]
    fn materials_travel_with_what_uses_them() {
        let mut d = grouped(true);
        d.insts[0].color = Some(Paint::of(1));
        d.bring(Paint::of(1));
        let own = Material::new("Mavi".into(), [0, 0, 250]);
        let blue = Paint::of(own.id);
        Arc::make_mut(&mut d.materials).add(Arc::new(own));
        d.enter(0);
        let faces: HashSet<u32> = d.model.faces().map(|f| f.0).take(2).collect();
        d.paint_faces(&faces, Some(blue), None);
        d.exit();
        d.bring(Paint::of(8));
        assert_eq!(d.paints(), [(Paint::of(1), 1), (blue, 2)]);

        let back = Doc::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!((back.materials.iter().count(), back.paints()), (3, d.paints()));
        // Pasted into another file, only what is needed comes along.
        let mut other = Doc::default();
        add_box(&mut other, 9.0);
        let clip = d.copy(&set([]), &set([]), &set([0]));
        other.paste(&clip, &shift(0.)).unwrap();
        assert_eq!(other.materials.iter().count(), 2);
        other.paste(&clip, &shift(3.)).unwrap();
        assert_eq!(other.materials.iter().count(), 2);

        d.drop_unused_materials();
        assert_eq!(d.materials.iter().count(), 2);
        d.repaint(blue, Some([1, 2, 3].into()));
        assert_eq!(d.paints(), [(Paint::of(1), 1), ([1, 2, 3].into(), 2)]);
        d.drop_material(1);
        assert!(d.insts[0].color.is_none() && d.materials.get(1).is_none());
    }

    #[test]
    fn exploding_keeps_pictures_in_place() {
        let mut d = grouped(false);
        d.insts[0].color = Some(Paint::of(1));
        d.bring(Paint::of(1));
        let xf = d.insts[0].xf;
        let f = d.defs[d.insts[0].def].model.faces().next().unwrap().1.clone();
        let p = d.defs[d.insts[0].def].model.v(f.loops[0][0]);
        let before = Uv::aligned(f.n).at(p);
        d.explode(&set([0]));
        let (i, _) = d.model.faces().find(|x| x.1.n.distance(f.n) < 1e-9).unwrap();
        assert!(d.model.uv_of(i, false).unwrap().at(xf.transform_point3(p)).distance(before) < 1e-9);
    }
}
