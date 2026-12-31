//! The box around what a tool acts on, with its grips.

use super::App;
use super::selection::Parts;
use crate::geom::EPS;
use crate::render::Item;
use glam::{BVec3, DAffine3, DVec3};
use std::collections::HashSet;

/// A box along an instance's own axes, or along those of the group being edited.
#[derive(Clone, Copy, Debug)]
pub struct Cage {
    /// The box's coordinates → active ones.
    pub xf: DAffine3,
    lo: DVec3,
    hi: DVec3,
    /// Directions in which it has no extent.
    pub flat: BVec3,
}

impl Cage {
    /// A single instance has its own axes unless `parallel` asks for the surrounding ones.
    pub fn of(app: &App, items: &HashSet<Item>, parallel: bool) -> Option<Self> {
        let p = Parts::of(items);
        let sole = if items.len() == 1 && !parallel { p.insts.iter().next().map(|&i| i as usize) } else { None };
        let (xf, (lo, hi)) = if let Some(i) = sole {
            (app.doc.insts.get(i)?.xf, app.doc.own_bounds(i)?)
        } else {
            let points = app.item_verts(items).into_iter().map(|v| app.doc.model.v(v)).map(|p| (p, p));
            let insts = p.insts.iter().filter_map(|&i| app.doc.inst_bounds(i as usize));
            (DAffine3::IDENTITY, points.chain(insts).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?)
        };
        let m = &xf.matrix3;
        let size = (hi - lo) * DVec3::new(m.x_axis.length(), m.y_axis.length(), m.z_axis.length());
        let flat = size.cmplt(DVec3::splat(2.0 * EPS));
        (!flat.all()).then_some(Self { xf, lo, hi, flat })
    }
    /// A point of the box in active coordinates; ±1 are its sides and 0 its middle.
    pub fn at(&self, g: DVec3) -> DVec3 {
        self.xf.transform_point3(self.inner(g))
    }
    /// The same in the box's own coordinates.
    pub fn inner(&self, g: DVec3) -> DVec3 {
        (self.lo + self.hi) * 0.5 + self.half() * g
    }
    pub fn half(&self) -> DVec3 {
        (self.hi - self.lo) * 0.5
    }
    /// Corners, middles of edges, middles of sides and the centre, as arguments for `at`.
    pub fn grips(&self) -> Vec<DVec3> {
        let range = |flat: bool| if flat { 0..=0 } else { -1..=1 };
        let mut v = vec![];
        for x in range(self.flat.x) {
            for y in range(self.flat.y) {
                v.extend(range(self.flat.z).map(|z| DVec3::new(x as f64, y as f64, z as f64)));
            }
        }
        v
    }
    /// Its edges in active coordinates.
    pub fn edges(&self) -> Vec<(DVec3, DVec3)> {
        let grips = self.grips();
        let full = grips.iter().map(|g| g.abs().element_sum()).fold(0.0, f64::max);
        let corners: Vec<DVec3> = grips.into_iter().filter(|g| g.abs().element_sum() == full).collect();
        let mut v = vec![];
        for (i, a) in corners.iter().enumerate() {
            v.extend(corners[i + 1..].iter().filter(|b| (*a - **b).abs().element_sum() == 2.0).map(|b| (self.at(*a), self.at(*b))));
        }
        v
    }
    /// The box after a transform in active coordinates.
    pub fn moved(self, by: &DAffine3) -> Self {
        Self { xf: *by * self.xf, ..self }
    }
    /// The transform in active coordinates that does `by` in the box's own ones.
    pub fn apply(&self, by: DAffine3) -> DAffine3 {
        self.xf * by * self.xf.inverse()
    }
    /// The side a world ray meets first, as an argument for `at`.
    pub fn side(&self, app: &App, ray: &crate::geom::Ray) -> Option<DVec3> {
        let inv = (app.doc.xf() * self.xf).inverse();
        let (o, d) = (inv.transform_point3(ray.o), inv.transform_vector3(ray.d));
        let (a, b) = ((self.lo - o) / d, (self.hi - o) / d);
        let (near, far) = (a.min(b), a.max(b));
        let t = near.max_element();
        if !(t > 0.0 && t <= far.min_element()) {
            return None;
        }
        let i = (0..3).find(|&i| near[i] == t)?;
        let mut g = DVec3::ZERO;
        g[i] = -d[i].signum();
        Some(g)
    }
}
