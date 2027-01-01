//! Random modelling checked against a grid of cells, which knows what the result must be.

use super::tests::{cube, p};
use super::*;

/// Small and repeatable (splitmix64).
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        v.get(self.below(v.len()))
    }
}
/// How many sequences to try: `FUZZ=5000`, from `SEED` on.
pub fn runs(few: u64) -> std::ops::Range<u64> {
    let read = |name: &str, or| std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or);
    let first = read("SEED", 1);
    first..first + read("FUZZ", few)
}

impl Model {
    /// What is wrong with the structure, if anything.
    pub fn fault(&self) -> Option<String> {
        let mut seen = HashSet::new();
        for (i, e) in self.edges() {
            if !self.has_vertex(e.a) || !self.has_vertex(e.b) || e.a == e.b {
                return Some(format!("edge {i} without ends"));
            }
            if !seen.insert(key(e.a, e.b)) {
                return Some(format!("edge {i} is there twice"));
            }
            if self.lookup.get(&key(e.a, e.b)) != Some(&i) {
                return Some(format!("edge {i} is not indexed"));
            }
        }
        if self.lookup.len() != seen.len() {
            return Some("index of edges that are gone".into());
        }
        if let Some((i, v)) = self.verts().find(|v| !v.1.is_finite()) {
            return Some(format!("vertex {i} at {v}"));
        }
        let mut all: Vec<(u32, DVec3)> = self.verts().collect();
        all.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        for (k, a) in all.iter().enumerate() {
            let twin = all[k + 1..].iter().take_while(|b| b.1.x - a.1.x < EPS).find(|b| b.1.distance(a.1) < EPS * 0.999);
            if let Some(b) = twin {
                return Some(format!("vertices {} and {} in one place {}", a.0, b.0, a.1));
            }
        }
        let mut sets = HashSet::new();
        for (i, f) in self.faces() {
            let sides: usize = f.loops.iter().map(Vec::len).sum();
            if f.loops.is_empty() || f.loops.iter().any(|l| l.len() < 3) || self.face_edges(f).count() != sides {
                return Some(format!("face {i} without sides"));
            }
            if (f.n.length() - 1.0).abs() > 1e-6 {
                return Some(format!("face {i} has normal {}", f.n));
            }
            let pl = self.plane(f);
            if let Some(q) = self.loops3(f).iter().flatten().find(|q| pl.dist(**q).abs() > 4.0 * EPS) {
                return Some(format!("face {i} is not flat: {}", pl.dist(*q)));
            }
            for (k, l) in self.loops3(f).iter().enumerate() {
                let a = newell(l).dot(f.n);
                if a.abs() > 1e-9 && (a > 0.0) != (k == 0) {
                    return Some(format!("loop {k} of face {i} runs the wrong way: {a}"));
                }
            }
            let mut set: Vec<u32> = f.loops.iter().flatten().copied().collect();
            set.sort_unstable();
            if !sets.insert(set) {
                return Some(format!("face {i} is there twice"));
            }
        }
        None
    }
    /// A place covered by two faces.
    pub fn doubled(&self) -> Option<String> {
        let fs: Vec<(u32, &Face, Plane, (DVec3, DVec3))> = self
            .faces()
            .map(|(i, f)| {
                let b = f.loops[0].iter().map(|&v| self.v(v)).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |b, p| (b.0.min(p), b.1.max(p)));
                (i, f, self.plane(f), b)
            })
            .collect();
        for (i, f, pl, _) in &fs {
            let b = pl.basis();
            let Some(q) = interior_point(&self.loops2(f, &b)) else { continue };
            let at = b.o + b.u * q.x + b.v * q.y;
            for (j, g, other, (lo, hi)) in &fs {
                let near = at.cmpge(*lo - EPS).all() && at.cmple(*hi + EPS).all();
                if i != j && near && pl.same(other) && inside(q, self.loops2(g, &b).iter().map(|l| &l[..])) {
                    return Some(format!("faces {i} and {j} both cover {at}"));
                }
            }
        }
        None
    }
}

const N: i32 = 8;
const CELL: f64 = 0.25;
type Cells = Vec<bool>;

fn index(c: [i32; 3]) -> Option<usize> {
    c.iter().all(|x| (-N..2 * N).contains(x)).then(|| c.iter().fold(0, |i, x| i * (3 * N) as usize + (x + N) as usize))
}
fn filled(m: &Model) -> Cells {
    let mut v = vec![false; (3 * N as usize).pow(3)];
    // One ray along X for every row, a little off the middle.
    let tris: Vec<[DVec3; 3]> = m.faces().flat_map(|(_, f)| m.triangles(f)).map(|t| t.map(|i| m.v(i))).collect();
    for y in -N..2 * N {
        for z in -N..2 * N {
            let o = p(-N as f64 * CELL - 1., (y as f64 + 0.4871) * CELL, (z as f64 + 0.5213) * CELL);
            let ray = Ray { o, d: DVec3::X };
            let mut hits: Vec<f64> = tris.iter().filter_map(|t| ray.triangle(t[0], t[1], t[2])).map(|t| o.x + t).collect();
            hits.sort_by(f64::total_cmp);
            for x in -N..2 * N {
                let at = (x as f64 + 0.5) * CELL;
                v[index([x, y, z]).unwrap()] = hits.iter().filter(|h| **h < at).count() % 2 == 1;
            }
        }
    }
    v
}
/// Cells in front of a face, one layer.
fn under(m: &Model, f: &Face) -> (usize, i32, Vec<[i32; 3]>) {
    let axis = f.n.abs().max_position();
    let level = (m.v(f.loops[0][0])[axis] / CELL).round() as i32;
    let b = Basis::new(DVec3::ZERO, f.n);
    let l2 = m.loops2(f, &b);
    let mut out = vec![];
    for i in -N..2 * N {
        for j in -N..2 * N {
            let mut c = [0; 3];
            (c[axis], c[(axis + 1) % 3], c[(axis + 2) % 3]) = (level, i, j);
            let mid = DVec3::from_array(c.map(|x| (x as f64 + 0.5) * CELL));
            if inside(b.to2(mid), l2.iter().map(|l| &l[..])) {
                out.push(c);
            }
        }
    }
    (axis, level, out)
}

/// A step that can be repeated without the ones before it.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Corner, size and plane of a rectangle, in cells.
    Rect { axis: usize, level: i32, at: [i32; 2], size: [i32; 2] },
    /// The face with this normal that covers a cell.
    Push { axis: usize, level: i32, up: bool, at: [i32; 2], by: i32 },
}

fn flat(axis: usize, level: i32, x: i32, y: i32) -> [i32; 3] {
    let mut c = [0; 3];
    (c[axis], c[(axis + 1) % 3], c[(axis + 2) % 3]) = (level, x, y);
    c
}
fn corner(c: [i32; 3]) -> DVec3 {
    DVec3::from_array(c.map(|x| x as f64 * CELL))
}

/// The filled cells that hang together with one, if only at a corner.
fn body(filled: &[bool], c: [i32; 3]) -> HashSet<usize> {
    let (mut seen, mut todo) = (HashSet::new(), vec![c]);
    while let Some(c) = todo.pop() {
        if index(c).is_some_and(|i| filled[i] && seen.insert(i)) {
            todo.extend((0..27).map(|k| [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1]));
        }
    }
    seen
}

/// What may happen next.
fn invent(m: &Model, d: &mut Dice) -> Option<Step> {
    let faces: Vec<u32> = m.faces().map(|x| x.0).collect();
    let f = m.face(*d.pick(&faces)?)?;
    let (axis, level, cells) = under(m, f);
    let c = *d.pick(&cells)?;
    let at = [c[(axis + 1) % 3], c[(axis + 2) % 3]];
    Some(if d.below(2) == 0 {
        Step::Rect { axis, level, at, size: [1 + d.below(4) as i32, 1 + d.below(4) as i32] }
    } else {
        Step::Push { axis, level, up: f.n[axis] > 0.0, at, by: (1 + d.below(5) as i32) * if d.below(2) == 0 { 1 } else { -1 } }
    })
}

/// Does a step and compares. `Ok(false)`: nothing more can be said about the model.
fn run(m: &mut Model, s: Step) -> Result<bool, String> {
    let was = filled(m);
    let found = |m: &Model, axis: usize, level: i32, at: [i32; 2], up: Option<bool>| {
        let c = flat(axis, level, at[0], at[1]);
        m.faces().filter(|(_, f)| f.n[axis].abs() > 0.9 && up.is_none_or(|u| (f.n[axis] > 0.0) == u)).find_map(|(i, f)| {
            let (_, l, cells) = under(m, f);
            (l == level && cells.contains(&c)).then_some((i, cells))
        })
    };
    match s {
        Step::Rect { axis, level, at: [x, y], size: [w, h] } => {
            // Only what stays on one face, its rim included.
            let Some((_, cells)) = found(m, axis, level, [x, y], None) else { return Ok(true) };
            if !(0..w * h).all(|k| cells.contains(&flat(axis, level, x + k % w, y + k / w))) {
                return Ok(true);
            }
            let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| corner(flat(axis, level, x, y)));
            let sides = [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])];
            // Tracing the rim of an opening closes it.
            let along = |&(p, q): &(DVec3, DVec3)| m.edges().any(|(_, e)| {
                let (d, a, b) = ((q - p).normalize(), m.v(e.a) - p, m.v(e.b) - p);
                let (x, y) = (a.dot(d), b.dot(d));
                a.cross(d).length() < 1e-9 && b.cross(d).length() < 1e-9 && x.max(y) > 1e-9 && x.min(y) < (q - p).length() - 1e-9
            });
            let traced = sides.iter().any(along);
            m.draw(&sides, false);
            if traced && filled(m) != was {
                return Ok(false);
            }
            if filled(m) != was {
                return Err("drawing changed the volume".into());
            }
        }
        Step::Push { axis, level, up, at, by } => {
            let Some((id, cells)) = found(m, axis, level, at, Some(up)) else { return Ok(true) };
            let Some(r) = m.push(id, by as f64 * CELL, Pull::Move) else { return Ok(true) };
            let done = r.dist / CELL;
            if (done - done.round()).abs() > 1e-3 {
                return Err(format!("went {done}"));
            }
            let steps = done.round() as i32;
            let mut want = was.clone();
            for s in 0..steps.abs() {
                for c in &cells {
                    let mut c = *c;
                    c[axis] = level + if (steps > 0) == up { s } else { -1 - s };
                    let Some(at) = index(c) else { return Ok(false) };
                    if was[at] == (steps > 0) {
                        // Ran through something else, which is allowed but no longer one solid.
                        return Ok(false);
                    }
                    want[at] = steps > 0;
                }
            }
            // A body pushed flat leaves a sheet.
            let start = |c: &[i32; 3]| {
                let mut c = *c;
                c[axis] = level - up as i32;
                c
            };
            if steps < 0 && cells.iter().any(|c| body(&was, start(c)).iter().all(|i| !want[*i])) {
                return Ok(false);
            }
            let now = filled(m);
            if now != want {
                return Err("CELLS are wrong".to_string());
            }
        }
    }
    let ef = m.edge_faces();
    if m.edges().any(|(i, _)| ef.get(&i).is_some_and(|f| f.len() % 2 == 1)) {
        // A line across an opening closes it with a partition.
        if matches!(s, Step::Rect { .. }) {
            return Ok(false);
        }
        return Err("OPEN".into());
    }
    if let Some(e) = m.fault().or_else(|| m.doubled()) {
        return Err(e);
    }
    if let Some((_, e)) = m.edges().find(|(i, _)| !ef.contains_key(i)) {
        return Err(format!("STRAY line {} {}", m.v(e.a), m.v(e.b)));
    }
    Ok(true)
}
fn replay(steps: &[Step]) -> Option<String> {
    let mut m = cube();
    for s in steps {
        match run(&mut m, *s) {
            Err(e) => return Some(e),
            Ok(true) => {}
            Ok(false) => return None,
        }
    }
    None
}

/// One sequence; on failure the fewest steps that still fail.
fn blocks(seed: u64) -> Result<(), String> {
    let (mut d, mut m, mut steps) = (Dice(seed), cube(), vec![]);
    let mut e = None;
    for _ in 0..14 {
        let Some(s) = invent(&m, &mut d) else { break };
        steps.push(s);
        match run(&mut m, s) {
            Ok(true) => {}
            Ok(false) => break,
            Err(why) => {
                e = Some(why);
                break;
            }
        }
    }
    let Some(mut e) = e else { return Ok(()) };
    let mut i = 0;
    while i < steps.len() {
        let mut fewer = steps.clone();
        fewer.remove(i);
        match replay(&fewer) {
            Some(why) => (steps, e, i) = (fewer, why, 0),
            None => i += 1,
        }
    }
    Err(format!("{e}\n{}", steps.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join("\n")))
}

#[test]
fn pushing_blocks_about_agrees_with_cells() {
    let bad: Vec<String> = runs(150).filter_map(|s| blocks(s).err().map(|e| format!("seed {s}: {e}"))).collect();
    if std::env::var("FUZZ").is_ok() {
        bad.iter().for_each(|b| println!("{b}\n"));
    }
    assert!(bad.is_empty(), "{} failed, first:\n{}", bad.len(), bad[..bad.len().min(4)].join("\n\n"));
}
