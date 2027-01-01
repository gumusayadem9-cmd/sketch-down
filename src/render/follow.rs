//! Bringing a scene made of many models up to date. What looks as it did before is kept or
//! copied instead of being worked out again: while one of ten thousand instances is dragged,
//! nothing changes but its own piece of the buffers.

use super::cut::Ends;
use super::{Item, Scene};
use crate::doc::Look;
use crate::geom::Plane;
use crate::model::Model;
use glam::{DAffine3, DVec3};
use std::ops::Range;
use std::sync::Arc;

type Bounds = Option<(DVec3, DVec3)>;

/// What one model added to a scene, and all that this depends on apart from the scene's settings.
pub struct Piece {
    model: [u64; 3],
    xf: DAffine3,
    owner: Item,
    look: Look,
    held: bool,
    /// Where it begins.
    from: Ends,
    curve: u32,
    bounds: Bounds,
    cut_by: Vec<Plane>,
    /// The size of the scene up to it, which cutting depends on; 0 for what is not cut.
    far: f64,
}

fn join(a: Bounds, b: Bounds) -> Bounds {
    match (a, b) {
        (Some((l, h)), Some((m, i))) => Some((l.min(m), h.max(i))),
        _ => a.or(b),
    }
}

/// Which words of a stream are no longer what they were, as one range around all of them.
#[derive(Default, Clone, Debug)]
pub struct Changed {
    /// The scene this was made from, by its `rev`.
    pub since: u64,
    pub tris: Range<usize>,
    pub lines: Range<usize>,
}

fn widen(r: &mut Range<usize>, by: Range<usize>) {
    if !by.is_empty() {
        *r = if r.start >= r.end { by } else { r.start.min(by.start)..r.end.max(by.end) };
    }
}

/// Everything up to here comes from models; what follows is added anew every time.
#[derive(Default)]
pub struct Pieces {
    all: Vec<Piece>,
    end: Ends,
    curve: u32,
}

/// A scene while the models in it are being gone through.
pub struct Follow {
    new: Scene,
    /// A scene with the settings of the new one and nothing in it.
    empty: Scene,
    /// The scene to copy from, unless `new` is that scene itself, being changed in place.
    old: Option<Arc<Scene>>,
    in_place: bool,
    /// The next piece of the old scene.
    at: usize,
}

impl Follow {
    /// `empty` has the settings and the number of the scene that takes the place of `old`.
    pub fn new(old: Arc<Scene>, empty: Scene) -> Self {
        let settings = |s: &Scene| (s.outlines, s.show_hidden, s.sections);
        let same = settings(&old) == settings(&empty)
            && Arc::ptr_eq(&old.materials, &empty.materials)
            && old.off == empty.off
            && old.tag_colors == empty.tag_colors;
        let mut out = Self { new: empty.like(), empty, old: None, in_place: false, at: 0 };
        if !same {
            return out;
        }
        match Arc::try_unwrap(old) {
            Ok(mut s) => {
                let end = s.pieces.end;
                s.shorten(&end);
                s.changed = Changed { since: s.rev, ..Changed::default() };
                (s.rev, s.bounds) = (out.new.rev, None);
                (s.guides, s.signs, s.planes, s.cut_by) = Default::default();
                (out.new, out.in_place) = (s, true);
            }
            Err(s) => out.old = Some(s),
        }
        out
    }

    pub fn add(&mut self, m: &Model, xf: DAffine3, owner: Item, look: Look, held: bool) {
        let model = m.stamps();
        let before = self.new.bounds;
        let same = |p: &Piece| {
            p.model == model && p.xf == xf && p.owner == owner && p.look == look && p.held == held && (p.far == 0.0 || p.far == reach(join(before, p.bounds)))
        };
        if self.in_place {
            if let Some(p) = self.new.pieces.all.get(self.at) {
                if same(p) {
                    self.new.bounds = join(before, p.bounds);
                    merge(&mut self.new.cut_by, &p.cut_by);
                    self.at += 1;
                    return;
                }
                if self.replace(m, xf, owner, &look, held) {
                    return;
                }
            }
            self.leave();
        } else if let Some(old) = &self.old
            && let Some(k) = old.pieces.all[self.at.min(old.pieces.all.len())..].iter().take(8).position(same)
        {
            let k = self.at + k;
            self.at = k + 1;
            let old = old.clone();
            return self.copy(&old, k..k + 1);
        }
        self.new.look = look.clone();
        self.new.piece(m, xf, owner, look, held);
    }

    /// Works a piece out anew and puts it in its old place, if it fits there.
    fn replace(&mut self, m: &Model, xf: DAffine3, owner: Item, look: &Look, held: bool) -> bool {
        let all = &mut self.new.pieces.all;
        let (from, curve) = (all[self.at].from, all[self.at].curve);
        let (to, next) = all.get(self.at + 1).map_or((self.new.pieces.end, self.new.pieces.curve), |p| (p.from, p.curve));
        let mut one = self.empty.like();
        (one.look, one.bounds, one.next_curve) = (look.clone(), self.new.bounds, curve);
        one.piece(m, xf, owner, look.clone(), held);
        if one.ends() != to.after(&from) || one.next_curve != next {
            return false;
        }
        let s = &mut self.new;
        s.tris[from.tris..to.tris].copy_from_slice(&one.tris);
        s.clear[from.clear..to.clear].copy_from_slice(&one.clear);
        s.lines[from.lines..to.lines].copy_from_slice(&one.lines);
        s.pick[from.pick..to.pick].copy_from_slice(&one.pick);
        s.verts[from.verts..to.verts].copy_from_slice(&one.verts);
        s.edges[from.edges..to.edges].copy_from_slice(&one.edges);
        s.curves[from.edges..to.edges].copy_from_slice(&one.curves);
        widen(&mut s.changed.tris, from.tris..to.tris);
        widen(&mut s.changed.lines, from.lines..to.lines);
        s.bounds = one.bounds;
        merge(&mut s.cut_by, &one.cut_by);
        s.pieces.all[self.at] = Piece { from, ..one.pieces.all.remove(0) };
        self.at += 1;
        true
    }

    /// Goes on with a new scene, because something got longer, shorter, or came in between.
    fn leave(&mut self) {
        let old = Arc::new(std::mem::replace(&mut self.new, self.empty.like()));
        self.in_place = false;
        self.copy(&old, 0..self.at);
        (self.new.bounds, self.new.cut_by) = (old.bounds, old.cut_by.clone());
        self.old = Some(old);
    }

    /// Takes over pieces that lie one after the other.
    fn copy(&mut self, old: &Scene, which: Range<usize>) {
        let all = &old.pieces.all;
        if which.is_empty() {
            return;
        }
        let from = all[which.start].from;
        let (to, next) = all.get(which.end).map_or((old.pieces.end, old.pieces.curve), |p| (p.from, p.curve));
        let s = &mut self.new;
        let here = s.ends();
        s.tris.extend_from_slice(&old.tris[from.tris..to.tris]);
        s.clear.extend_from_slice(&old.clear[from.clear..to.clear]);
        s.lines.extend_from_slice(&old.lines[from.lines..to.lines]);
        s.pick.extend_from_slice(&old.pick[from.pick..to.pick]);
        s.verts.extend_from_slice(&old.verts[from.verts..to.verts]);
        s.edges.extend_from_slice(&old.edges[from.edges..to.edges]);
        // Curves are numbered through the whole scene.
        let (base, first) = (s.next_curve, all[which.start].curve);
        s.curves.extend(old.curves[from.edges..to.edges].iter().map(|c| if *c > 0 { c - first + base } else { 0 }));
        s.next_curve = next - first + base;
        for p in &all[which] {
            s.bounds = join(s.bounds, p.bounds);
            merge(&mut s.cut_by, &p.cut_by);
            s.pieces.all.push(Piece {
                look: p.look.clone(),
                cut_by: p.cut_by.clone(),
                from: p.from.after(&from).before(&here),
                curve: p.curve - first + base,
                ..*p
            });
        }
    }

    pub fn finish(mut self) -> Scene {
        let s = &mut self.new;
        if self.in_place {
            if let Some(p) = s.pieces.all.get(self.at) {
                (s.pieces.end, s.pieces.curve) = (p.from, p.curve);
                s.pieces.all.truncate(self.at);
                let end = s.pieces.end;
                s.shorten(&end);
            }
        } else {
            (s.pieces.end, s.pieces.curve) = (s.ends(), s.next_curve);
        }
        s.next_curve = s.pieces.curve;
        self.new
    }
}

fn reach(b: Bounds) -> f64 {
    b.map_or(0.0, |(lo, hi)| lo.abs().max(hi.abs()).max_element())
}
fn merge(all: &mut Vec<Plane>, new: &[Plane]) {
    for pl in new {
        if !all.contains(pl) {
            all.push(*pl);
        }
    }
}

impl Scene {
    /// An empty one with the same settings.
    fn like(&self) -> Self {
        Self {
            rev: self.rev,
            outlines: self.outlines,
            show_hidden: self.show_hidden,
            sections: self.sections,
            materials: self.materials.clone(),
            off: self.off.clone(),
            tag_colors: self.tag_colors.clone(),
            ..Self::default()
        }
    }
    /// Adds a model and remembers how. What is `held` is drawn before others in the same place.
    fn piece(&mut self, m: &Model, xf: DAffine3, owner: Item, look: Look, held: bool) {
        let (from, curve, before) = (self.ends(), self.next_curve, std::mem::take(&mut self.cut_by));
        let bounds = self.add(m, &xf, Some(owner), &held.then_some(owner).into_iter().collect());
        let cut_by = std::mem::replace(&mut self.cut_by, before);
        merge(&mut self.cut_by, &cut_by);
        let far = if look.cuts.is_empty() { 0.0 } else { reach(self.bounds) };
        self.pieces.all.push(Piece { model: m.stamps(), xf, owner, look, held, from, curve, bounds, cut_by, far });
    }
    /// What differs from the scene with the number `since`, if that is known.
    pub fn changed(&self, since: u64) -> Option<[Range<usize>; 2]> {
        let (c, end) = (&self.changed, self.pieces.end);
        let mut out = [c.tris.clone(), c.lines.clone()];
        widen(&mut out[0], end.tris..self.tris.len());
        widen(&mut out[1], end.lines..self.lines.len());
        (c.since > 0 && c.since == since).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{LINE_WORDS, TRI_WORDS};
    use std::collections::HashSet;
    use crate::model::same::{Dice, work};
    use crate::render::{LINE_WORDS, TRI_WORDS};
    use crate::section::SectionLook;
    use glam::dvec3;

    fn same(a: &Scene, b: &Scene) {
        assert!(a.tris == b.tris && a.clear == b.clear && a.lines == b.lines && a.curves == b.curves);
        assert_eq!((a.bounds, &a.cut_by, a.next_curve), (b.bounds, &b.cut_by, b.next_curve));
        let rest = |s: &Scene| format!("{:?} {:?} {:?}", s.pick, s.verts, s.edges);
        assert_eq!(rest(a), rest(b));
    }

    /// Random changes, each time compared with a scene made from nothing.
    #[test]
    fn kept_scenes_are_as_if_made_anew() {
        let mut d = Dice(5);
        let mut models: Vec<Model> = (0..4).map(|_| Model::default()).collect();
        let mut parts: Vec<(usize, DAffine3, Look)> = vec![];
        let mut scene = Arc::new(Scene::default());
        let pl = Plane::new(dvec3(1., 2., 1.), dvec3(1., 2., 3.).normalize());
        let materials: Arc<crate::material::Materials> = Arc::default();
        let (mut kept, mut patched) = (None, 0);
        for rev in 1..400 {
            let k = d.below(parts.len());
            let xf = DAffine3::from_translation(dvec3(d.below(9) as f64, d.below(9) as f64, 0.));
            match d.below(7) {
                0 => _ = work(&mut models[d.below(4)], &mut d),
                1 | 2 => parts.insert(k, (d.below(4), xf, Look::default())),
                3 if parts.len() > 3 => _ = parts.remove(k),
                4 if !parts.is_empty() => parts[k].2.cuts = if d.below(2) == 0 { vec![pl] } else { vec![] },
                _ if !parts.is_empty() => parts[k].1 = xf,
                _ => {}
            }
            let mut empty = Scene::new(rev);
            empty.outlines = rev % 50 > 10;
            (empty.sections, empty.materials) = (SectionLook::default(), materials.clone());
            let mut plain = empty.like();
            // Something else may still be holding the last one.
            kept = (d.below(4) == 0).then(|| scene.clone());
            let before = scene.tris.clone();
            let mut f = Follow::new(std::mem::take(&mut scene), empty);
            for (i, (m, xf, look)) in parts.iter().enumerate() {
                f.add(&models[*m], *xf, Item::Inst(i as u32), look.clone(), false);
                plain.look = look.clone();
                plain.add(&models[*m], xf, Some(Item::Inst(i as u32)), &HashSet::new());
            }
            let s = f.finish();
            same(&s, &plain);
            if let Some([tris, _]) = s.changed(rev - 1) {
                // What the graphics card has is right after writing that part again.
                let mut card = before;
                card.resize(s.tris.len(), 0);
                card[tris.clone()].copy_from_slice(&s.tris[tris]);
                assert!(card == s.tris);
                patched += 1;
            }
            // Notes come after the models, and go away again.
            let mut s = s;
            s.highlight(DVec3::ZERO, DVec3::X, false);
            scene = Arc::new(s);
        }
        drop(kept);
        assert!(patched > 50, "{patched}");
        assert!(scene.tris.len() > TRI_WORDS && scene.lines.len() > LINE_WORDS);
    }
}
