//! The solid tools on groups and components.

use super::{Def, Doc, Inst};
use crate::frame::{mirrored, usable};
use crate::model::Model;
use crate::model::solid::{Flaw, Op, combine};
use glam::{DAffine3, DMat3, DVec3};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidOp {
    /// `Union` without the voids inside.
    Shell,
    Union,
    /// The first is taken out of the second, and is used up.
    Subtract,
    /// `Subtract` that leaves the first.
    Trim,
    Intersect,
    /// Into what only the first has, only the second, and both.
    Split,
}

/// Why an operation cannot be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Flaw(Flaw),
    /// Holds groups of its own.
    Nested,
    Locked,
    /// The two have no volume in common.
    Apart,
    /// Nothing would be left.
    Vanished,
    /// Surfaces too close to each other to tell which is in front.
    Muddled,
}

impl Doc {
    /// What keeps an instance from being used as a solid.
    pub fn solid_refusal(&self, i: usize) -> Option<Refusal> {
        let x = self.insts.get(i)?;
        if x.locked {
            return Some(Refusal::Locked);
        }
        let (m, insts) = self.parts(x.def);
        if insts.is_empty() { self.placed(x, &DAffine3::IDENTITY, m).flaw().map(Refusal::Flaw) } else { Some(Refusal::Nested) }
    }
    /// The model of an instance in the coordinates `frame` has in the active definition.
    pub(super) fn placed(&self, x: &Inst, frame: &DAffine3, m: &Model) -> Model {
        let to = frame.inverse() * x.xf;
        let mut m = m.clone();
        if !to.abs_diff_eq(DAffine3::IDENTITY, 1e-12) {
            let all = m.verts().map(|v| v.0).collect();
            m.transform(&all, &to);
        }
        m
    }
    /// Combines solids into groups named after `stem`, which take their place; returns their
    /// instances. On refusal nothing has changed, and the number says which of `which` is to blame.
    pub fn solid_op(&mut self, op: SolidOp, which: &[usize], stem: &str) -> Result<Vec<usize>, (Option<usize>, Refusal)> {
        use SolidOp::*;
        let why = |r| (None, r);
        // The one whose axes the result keeps.
        let main = match op {
            Subtract | Trim => which.last(),
            _ => which.first(),
        };
        let Some(main) = main.and_then(|&i| self.insts.get(i)).copied() else { return Ok(vec![]) };
        let frame = upright(&main.xf);
        // Paints of the instances only go into the faces if they differ, or if they are
        // pictures: those follow the axes, which change.
        let one = !main.color.is_some_and(|p| self.textured(p)) && which.iter().all(|&i| self.insts.get(i).is_some_and(|x| x.color == main.color));
        let mut solids = vec![];
        for &i in which {
            let Some(x) = self.insts.get(i) else { return Ok(vec![]) };
            if x.locked {
                return Err((Some(i), Refusal::Locked));
            }
            let (m, insts) = self.parts(x.def);
            if !insts.is_empty() {
                return Err((Some(i), Refusal::Nested));
            }
            let mut m = if let (false, Some(c)) = (one, x.color) { m.with_base_colour(c) } else { m.clone() };
            self.pinned(&mut m);
            solids.push(self.placed(x, &frame, &m).outward().map_err(|f| (Some(i), Refusal::Flaw(f)))?);
        }
        let pair = |a: &Model, b: &Model, ops: &[Op]| combine(a, b, ops).map_err(|_| why(Refusal::Muddled));
        let chain = |op: Op| -> Result<Model, (Option<usize>, Refusal)> {
            let mut all = solids.iter();
            let mut m = all.next().unwrap().clone();
            for s in all {
                // Solids can come to touch in an edge only, which the next step cannot use.
                m = m.outward().map_err(|f| why(Refusal::Flaw(f)))?;
                m = pair(&m, s, &[op])?.remove(0);
                if m.is_empty() {
                    return Err(why(Refusal::Apart));
                }
            }
            Ok(m)
        };
        let tag = which.first().and_then(|&i| self.insts.get(i)).map_or(0, |x| x.tag);
        let results = match op {
            Shell => vec![chain(Op::Union)?.without_voids()],
            Union => vec![chain(Op::Union)?],
            Intersect => vec![chain(Op::Intersect)?],
            Subtract | Trim | Split => {
                let [first, second] = &solids[..] else { return Ok(vec![]) };
                let mut r = pair(second, first, &[Op::Intersect, Op::Subtract])?;
                if r[0].is_empty() {
                    return Err(why(Refusal::Apart));
                }
                if op == Split {
                    r.extend(pair(first, second, &[Op::Subtract])?);
                } else {
                    r.remove(0);
                }
                r.retain(|m| !m.is_empty());
                r
            }
        };
        if results.is_empty() {
            return Err(why(Refusal::Vanished));
        }
        let gone: HashSet<u32> = which.iter().skip((op == Trim) as usize).map(|&i| i as u32).collect();
        self.remove_insts(&gone);
        let first = self.insts.len();
        for mut model in results {
            let Some((low, _)) = model.bounds() else { continue };
            let all = model.verts().map(|v| v.0).collect();
            model.translate(&all, -low);
            let name = self.next_name(stem);
            self.defs.push(Arc::new(Def { name, component: false, model, ..Def::default() }));
            let xf = frame * DAffine3::from_translation(low);
            self.insts.push(Inst { color: main.color.filter(|_| one), tag, ..Inst::new(self.defs.len() - 1, xf) });
        }
        Ok((first..self.insts.len()).collect())
    }
}

/// The position and rotation of a placement, without what it scales and mirrors; without
/// any rotation if its axes are not square to each other.
fn upright(xf: &DAffine3) -> DAffine3 {
    let m = &xf.matrix3;
    let [x, y, z] = [m.x_axis, m.y_axis, m.z_axis].map(DVec3::normalize);
    let square = [x.dot(y), y.dot(z), z.dot(x)].iter().all(|d| d.abs() < 1e-9);
    let z = if mirrored(xf) { -z } else { z };
    let matrix3 = if square { DMat3::from_cols(x, y, z) } else { DMat3::IDENTITY };
    let r = DAffine3 { matrix3, translation: xf.translation };
    if usable(&r) { r } else { DAffine3::IDENTITY }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Look;
    use crate::material::{Paint, Uv};
    use glam::dvec3;

    /// Cubes with edge 2 as groups at the given places.
    fn cubes(at: &[DAffine3]) -> Doc {
        let mut d = Doc::default();
        for xf in at {
            let p = [(0., 0.), (2., 0.), (2., 2.), (0., 2.)].map(|(x, y)| dvec3(x, y, 0.));
            d.model.draw(&[(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])], false);
            let (f, n) = d.model.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
            d.model.push_pull(f, 2. * n).unwrap();
            let faces = d.model.faces().map(|f| f.0).collect();
            let i = d.make_group(&faces, &HashSet::new(), &HashSet::new(), false, "Grup").unwrap();
            assert!(d.transform_insts(&HashSet::from([i as u32]), xf));
        }
        d
    }
    fn at(x: f64, y: f64, z: f64) -> DAffine3 {
        DAffine3::from_translation(dvec3(x, y, z))
    }
    fn volumes(d: &Doc) -> Vec<f64> {
        (0..d.insts.len()).map(|i| (d.inst_volume(i).unwrap() * 1e6).round() / 1e6).collect()
    }

    #[test]
    fn every_operation() {
        let base = cubes(&[DAffine3::IDENTITY, at(1., 1., 1.)]);
        for (op, left) in [
            (SolidOp::Shell, vec![15.]),
            (SolidOp::Union, vec![15.]),
            (SolidOp::Subtract, vec![7.]),
            (SolidOp::Trim, vec![8., 7.]),
            (SolidOp::Intersect, vec![1.]),
            (SolidOp::Split, vec![1., 7., 7.]),
        ] {
            let mut d = base.clone();
            let new = d.solid_op(op, &[0, 1], "Sonuç").unwrap();
            assert_eq!(volumes(&d), left, "{op:?}");
            assert!(new.iter().all(|&i| d.solid_refusal(i).is_none() && d.name(d.insts[i].def).starts_with("Sonuç")));
            assert!(Doc::from_json(&d.to_json().unwrap()).is_ok());
        }
        // The first cuts the second, whichever was made first.
        let mut d = base.clone();
        d.solid_op(SolidOp::Subtract, &[0, 1], "S").unwrap();
        assert_eq!(d.inst_bounds(0).unwrap().1, dvec3(3., 3., 3.));
        let mut d = base.clone();
        d.solid_op(SolidOp::Subtract, &[1, 0], "S").unwrap();
        assert_eq!(d.inst_bounds(0).unwrap().0, DVec3::ZERO);
    }

    #[test]
    fn stretched_mirrored_and_turned_groups() {
        let t = DAffine3::from_axis_angle(dvec3(1., 2., 0.5).normalize(), 0.8) * DAffine3::from_scale(dvec3(-1., 0.5, 2.));
        let d = cubes(&[DAffine3::IDENTITY, at(0.3, 0.2, 0.1) * t]);
        let (mut u, mut i) = (d.clone(), d.clone());
        u.solid_op(SolidOp::Union, &[1, 0], "S").unwrap();
        i.solid_op(SolidOp::Intersect, &[1, 0], "S").unwrap();
        let sum = u.inst_volume(0).unwrap() + i.inst_volume(0).unwrap();
        assert!((sum - 16.).abs() < 1e-3, "{sum}");
        // The result has the axes of the first, without its scale.
        let m = u.insts[0].xf.matrix3;
        assert!((m.determinant() - 1.).abs() < 1e-9);
        assert!(m.x_axis.cross(t.matrix3.x_axis).length() < 1e-9);
        // A sheared one works too.
        let shear = DAffine3::from_mat3(DMat3::from_cols(DVec3::X, dvec3(0.5, 1., 0.), DVec3::Z));
        let mut d = cubes(&[shear, at(1., 1., 1.)]);
        d.solid_op(SolidOp::Shell, &[0, 1], "S").unwrap();
        assert!(d.solid_refusal(0).is_none());
    }

    #[test]
    fn several_at_once_and_voids() {
        let mut d = cubes(&[DAffine3::IDENTITY, at(2., 0., 0.), at(1., 1., 1.)]);
        d.solid_op(SolidOp::Union, &[0, 1, 2], "S").unwrap();
        assert_eq!(volumes(&d), [22.]);
        // A cube inside a larger one, taken out and closed again.
        let mut d = cubes(&[at(1., 1., 1.), DAffine3::from_scale(DVec3::splat(2.))]);
        d.solid_op(SolidOp::Subtract, &[0, 1], "S").unwrap();
        assert_eq!(volumes(&d), [56.]);
        let mut u = d.clone();
        u.solid_op(SolidOp::Union, &[0], "S").unwrap();
        assert_eq!(volumes(&u), [56.]);
        d.solid_op(SolidOp::Shell, &[0], "S").unwrap();
        assert_eq!(volumes(&d), [64.]);
    }

    #[test]
    fn refusals_change_nothing() {
        let base = cubes(&[DAffine3::IDENTITY, at(5., 0., 0.), DAffine3::IDENTITY]);
        let mut d = base.clone();
        assert_eq!(d.solid_op(SolidOp::Subtract, &[0, 1], "S"), Err((None, Refusal::Apart)));
        assert_eq!(d.solid_op(SolidOp::Intersect, &[0, 1], "S"), Err((None, Refusal::Apart)));
        assert_eq!(d.solid_op(SolidOp::Subtract, &[0, 2], "S"), Err((None, Refusal::Vanished)));
        // Only the pieces there are.
        let mut s = d.clone();
        assert_eq!(s.solid_op(SolidOp::Split, &[0, 2], "S").map(|v| v.len()), Ok(1));
        assert_eq!(d.insts, base.insts);
        d.enter(1);
        d.model.erase_faces([0]);
        d.exit();
        assert!(matches!(d.solid_op(SolidOp::Union, &[0, 1], "S"), Err((Some(1), Refusal::Flaw(Flaw::Open(_))))));
        d.make_group(&HashSet::new(), &HashSet::new(), &HashSet::from([0, 2]), false, "G");
        assert_eq!(d.solid_refusal(1), Some(Refusal::Nested));
    }

    #[test]
    fn colours_of_the_groups() {
        let (red, blue) = (Some([200, 0, 0].into()), Some([0, 0, 200].into()));
        let mut d = cubes(&[DAffine3::IDENTITY, at(1., 1., 1.)]);
        d.paint_insts(&HashSet::from([0, 1]), red);
        let mut same = d.clone();
        same.solid_op(SolidOp::Subtract, &[0, 1], "S").unwrap();
        assert_eq!(same.insts[0].color, red);
        d.paint_insts(&HashSet::from([1]), blue);
        d.solid_op(SolidOp::Subtract, &[0, 1], "S").unwrap();
        let m = d.flat()[1].0.clone();
        assert_eq!(d.insts[0].color, None);
        assert_eq!(m.faces().filter(|(_, f)| f.color.front == red).count(), 3);
        assert_eq!(m.faces().filter(|(_, f)| f.color.front == blue).count(), 6);
    }

    /// Faces with a picture in the scene: normal, a corner and the picture's place at any point.
    type Papered = (DVec3, Vec<DVec3>, Box<dyn Fn(DVec3) -> glam::DVec2>);
    fn papered(d: &Doc) -> Vec<Papered> {
        let mut all: Vec<Papered> = vec![];
        d.visit_looks(0, DAffine3::IDENTITY, Look::default(), &mut |m, xf, look| {
            for (_, f) in m.faces() {
                let uv = f.color.front.or(look.color).unwrap().uv().unwrap_or_else(|| Uv::aligned(f.n)).on(f.n);
                let corners = f.loops[0].iter().map(|&v| xf.transform_point3(m.v(v))).collect();
                all.push((xf.transform_vector3(f.n), corners, Box::new(move |p| uv.at(xf.inverse().transform_point3(p)))));
            }
        });
        all
    }

    #[test]
    fn pictures_stay_where_they_are() {
        let turned = at(1.1, 0.9, 0.8) * DAffine3::from_rotation_z(0.4);
        // One picture on both groups, one each, and one on a single face that was moved there.
        for paints in [[Some(1), Some(1)], [Some(1), Some(2)], [Some(2), None]] {
            let mut base = cubes(&[DAffine3::IDENTITY, turned]);
            for (i, p) in (0..).zip(paints) {
                let Some(id) = p else {
                    base.enter(i as usize);
                    let all = base.model.faces().map(|f| f.0).collect();
                    let uv = Uv { u: [0.3, 1., 0.2, 0.7], v: [-1., 0.3, 1., 0.1], projected: false };
                    base.paint_faces(&all, Some(Paint::of(1).placed(uv)), Some((0, uv)));
                    base.exit();
                    continue;
                };
                base.bring(Paint::of(id));
                base.paint_insts(&HashSet::from([i]), Some(Paint::of(id)));
            }
            assert!(base.paints().iter().all(|p| base.textured(p.0)));
            let before = papered(&base);
            for op in [SolidOp::Shell, SolidOp::Union, SolidOp::Subtract, SolidOp::Trim, SolidOp::Intersect, SolidOp::Split] {
                let mut d = base.clone();
                d.solid_op(op, &[0, 1], "S").unwrap();
                let after = papered(&d);
                assert!(after.len() >= 6);
                for (n, corners, place) in after {
                    let same = |b: &&Papered| {
                        let level = corners.iter().all(|p| (*p - b.1[0]).dot(b.0).abs() < 1e-6);
                        b.0.dot(n).abs() > 1.0 - 1e-9 && level && corners.iter().all(|p| place(*p).distance((b.2)(*p)) < 1e-6)
                    };
                    assert!(before.iter().any(|b| same(&b)), "{op:?} {paints:?} {n}");
                }
            }
        }
    }
}
