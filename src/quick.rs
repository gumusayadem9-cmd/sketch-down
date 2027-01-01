//! Collections for the numbers that parts of a model have.

use glam::DVec3;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Far quicker than the standard hash, which guards against keys chosen to collide. Here
/// the keys are numbers we gave out ourselves.
#[derive(Default, Clone, Copy)]
pub struct Mix(u64);

impl Mix {
    fn add(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}
impl Hasher for Mix {
    fn finish(&self) -> u64 {
        // The table looks at the lowest and the highest bits.
        self.0 ^ self.0 >> 32
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.add(*b as u64));
    }
    fn write_u32(&mut self, x: u32) {
        self.add(x as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.add(x);
    }
    fn write_i64(&mut self, x: i64) {
        self.add(x as u64);
    }
    fn write_usize(&mut self, x: usize) {
        self.add(x as u64);
    }
}

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Mix>>;
pub type Set<K> = HashSet<K, BuildHasherDefault<Mix>>;

/// A set of numbers below some limit.
#[derive(Clone, Debug, Default)]
pub struct Marks(Vec<bool>);

impl Marks {
    /// Empty, for numbers below `n`.
    pub fn none(n: usize) -> Self {
        Self(vec![false; n])
    }
    /// Those of `all` that are below `n`.
    pub fn of<'a>(n: usize, all: impl IntoIterator<Item = &'a u32>) -> Self {
        let mut s = Self::none(n);
        all.into_iter().for_each(|i| _ = s.insert(*i));
        s
    }
    pub fn contains(&self, i: &u32) -> bool {
        self.0.get(*i as usize).copied().unwrap_or(false)
    }
    /// Whether it is new. Numbers beyond the limit are left out.
    pub fn insert(&mut self, i: u32) -> bool {
        self.0.get_mut(i as usize).is_some_and(|x| !std::mem::replace(x, true))
    }
    pub fn remove(&mut self, i: u32) -> bool {
        self.0.get_mut(i as usize).is_some_and(std::mem::take)
    }
    /// In ascending order.
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().enumerate().filter(|x| *x.1).map(|x| x.0 as u32)
    }
    pub fn any(&self) -> bool {
        self.0.contains(&true)
    }
}

/// Boxes in space, sorted into a grid, to find quickly which of them others may touch.
pub struct Boxes {
    lo: DVec3,
    /// Cells per metre, along the two axes on which the boxes lie farthest apart.
    per: [f64; 2],
    axes: [usize; 2],
    side: usize,
    /// Where the entries of each cell begin.
    start: Vec<u32>,
    entries: Vec<u32>,
    /// Those that would be in too many cells.
    large: Vec<u32>,
    all: Vec<(DVec3, DVec3)>,
}


impl Boxes {
    pub fn new(all: Vec<(DVec3, DVec3)>) -> Self {
        let (lo, hi) = all.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, x| (b.0.min(x.0), b.1.max(x.1)));
        let size = (hi - lo).max(DVec3::splat(1e-9));
        let mut axes = [0, 1, 2];
        axes.sort_by(|&i, &j| size[j].total_cmp(&size[i]));
        let axes = [axes[0], axes[1]];
        let side = (all.len() as f64).sqrt().ceil().clamp(1.0, 1024.0) as usize;
        let per = axes.map(|i| side as f64 / size[i]);
        let mut s = Self { lo, per, axes, side, start: vec![0; side * side + 1], entries: vec![], large: vec![], all };
        let spans: Vec<[usize; 4]> = s.all.iter().map(|b| s.span(b.0, b.1)).collect();
        let wide = |c: &[usize; 4]| (c[2] - c[0] + 1) * (c[3] - c[1] + 1) > 16;
        let cells = |c: [usize; 4]| (c[0]..=c[2]).flat_map(move |x| (c[1]..=c[3]).map(move |y| x * side + y));
        for (i, c) in spans.iter().enumerate() {
            if wide(c) { s.large.push(i as u32) } else { cells(*c).for_each(|k| s.start[k + 1] += 1) }
        }
        for k in 0..side * side {
            s.start[k + 1] += s.start[k];
        }
        let mut next = s.start.clone();
        s.entries = vec![0; s.start[side * side] as usize];
        for (i, c) in spans.iter().enumerate().filter(|x| !wide(x.1)) {
            for k in cells(*c) {
                s.entries[next[k] as usize] = i as u32;
                next[k] += 1;
            }
        }
        s
    }
    fn span(&self, lo: DVec3, hi: DVec3) -> [usize; 4] {
        let at = |p: DVec3, k: usize| (((p - self.lo)[self.axes[k]] * self.per[k]).max(0.0) as usize).min(self.side - 1);
        [at(lo, 0), at(lo, 1), at(hi, 0), at(hi, 1)]
    }
    /// Puts the numbers of the boxes that overlap or touch this one into `out`, in ascending order.
    pub fn touching(&self, lo: DVec3, hi: DVec3, out: &mut Vec<u32>) {
        out.clear();
        let c = self.span(lo, hi);
        let touch = |i: &u32| {
            let b = &self.all[*i as usize];
            b.0.cmple(hi).all() && lo.cmple(b.1).all()
        };
        for x in c[0]..=c[2] {
            // The cells of one row lie side by side.
            let r = self.start[x * self.side + c[1]] as usize..self.start[x * self.side + c[3] + 1] as usize;
            out.extend(self.entries[r].iter().filter(|i| touch(i)));
        }
        out.extend(self.large.iter().filter(|i| touch(i)));
        out.sort_unstable();
        out.dedup();
    }
}

/// Points, to find those close to a place.
pub struct Spots {
    at: Vec<DVec3>,
    /// The last point in each cell, and for each point the one before it in the same cell.
    last: Map<[i64; 3], u32>,
    before: Vec<u32>,
    near: f64,
}

impl Spots {
    pub fn new(near: f64, at: impl ExactSizeIterator<Item = DVec3>) -> Self {
        let n = at.len();
        let mut s = Self { at: Vec::with_capacity(n), last: Map::with_capacity_and_hasher(n, Default::default()), before: Vec::with_capacity(n), near };
        at.for_each(|p| _ = s.add(p));
        s
    }
    fn cell(&self, p: DVec3) -> [i64; 3] {
        (p / (self.near * 8.0)).floor().to_array().map(|c| c as i64)
    }
    /// Returns its number.
    pub fn add(&mut self, p: DVec3) -> u32 {
        let i = self.at.len() as u32;
        let before = self.last.insert(self.cell(p), i).unwrap_or(u32::MAX);
        self.before.push(before);
        self.at.push(p);
        i
    }
    /// Passes on the numbers of all points closer than `near`, in no particular order.
    pub fn around(&self, p: DVec3, mut f: impl FnMut(u32)) {
        let (lo, hi) = (self.cell(p - self.near), self.cell(p + self.near));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let mut i = self.last.get(&[x, y, z]).copied().unwrap_or(u32::MAX);
                    while let Some(q) = self.at.get(i as usize) {
                        if q.distance_squared(p) < self.near * self.near {
                            f(i);
                        }
                        i = self.before[i as usize];
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::same::Dice;

    #[test]
    fn boxes_are_found_as_by_looking_at_all() {
        let mut d = Dice(7);
        for round in 0..60 {
            let flat = round % 3 == 0;
            let mut one = |size: usize| {
                let p = DVec3::from_array(std::array::from_fn(|_| d.below(100) as f64));
                let s = DVec3::from_array(std::array::from_fn(|_| d.below(size) as f64));
                let p = if flat { p.with_z(3.0) } else { p };
                (p, p + if flat { s.with_z(0.0) } else { s })
            };
            let all: Vec<_> = (0..round * 5).map(|i| one(if i % 9 == 0 { 90 } else { 6 })).collect();
            let grid = Boxes::new(all.clone());
            for _ in 0..40 {
                let (lo, hi) = one(20);
                let mut found = vec![];
                grid.touching(lo, hi, &mut found);
                let want: Vec<u32> = (0..all.len() as u32).filter(|i| {
                    let b = all[*i as usize];
                    b.0.cmple(hi).all() && lo.cmple(b.1).all()
                }).collect();
                assert_eq!(found, want);
            }
            grid.touching(DVec3::NEG_INFINITY, DVec3::INFINITY, &mut vec![]);
        }
    }

    #[test]
    fn points_are_found_across_cells() {
        let mut d = Dice(3);
        // Around the corner of eight cells, in steps smaller than the distance that counts.
        let mut one = || DVec3::from_array(std::array::from_fn(|_| (d.below(9) as f64 - 4.0) * 0.4));
        let all: Vec<DVec3> = (0..300).map(|_| one()).collect();
        let s = Spots::new(1.0, all.iter().copied());
        for _ in 0..100 {
            let p = one();
            let mut found = vec![];
            s.around(p, |i| found.push(i));
            found.sort_unstable();
            let want: Vec<u32> = (0..300).filter(|i| all[*i as usize].distance_squared(p) < 1.0).collect();
            assert_eq!(found, want);
        }
    }
}
