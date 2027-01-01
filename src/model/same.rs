//! Random work on random models, for comparing versions of the kernel with each other.

use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Repeatable random numbers.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> Option<T> {
        all.get(self.below(all.len())).copied()
    }
    /// Somewhere on a coarse grid, so that things often meet.
    fn spot(&mut self) -> DVec3 {
        DVec3::from_array(std::array::from_fn(|_| self.below(9) as f64 * 0.5))
    }
    fn step(&mut self) -> DVec3 {
        DVec3::from_array(std::array::from_fn(|_| [0.0, 0.0, 0.5, -0.5, 1.0, -1.0, 0.37][self.below(7)]))
    }
    fn spin(&mut self) -> DAffine3 {
        let axis = [DVec3::X, DVec3::Y, DVec3::Z][self.below(3)];
        let angle = [std::f64::consts::FRAC_PI_2, std::f64::consts::PI, 0.4][self.below(3)];
        let c = self.spot();
        DAffine3::from_translation(c) * DAffine3::from_axis_angle(axis, angle) * DAffine3::from_translation(-c)
    }
}

/// Changes a model in some way a user could.
pub fn work(m: &mut Model, d: &mut Dice) -> String {
    let faces: Vec<u32> = m.faces().map(|f| f.0).collect();
    let edges: Vec<u32> = m.edges().map(|e| e.0).collect();
    let corners = |m: &Model, d: &mut Dice| -> HashSet<u32> {
        let some: HashSet<u32> = match d.below(3) {
            0 => d.of(&edges).and_then(|e| m.edge(e)).map(|e| [e.a, e.b]).into_iter().flatten().collect(),
            _ => d.of(&faces).and_then(|f| m.face(f)).into_iter().flat_map(|f| f.loops.iter().flatten().copied()).collect(),
        };
        if d.below(2) == 0 { m.connected(&some) } else { some }
    };
    let kind = if faces.len() < 4 { d.below(4) } else { d.below(16) };
    match kind {
        0 | 1 => {
            let (p, k) = (d.spot(), d.below(3));
            let (u, v) = (DVec3::AXES[(k + 1) % 3] * (d.below(4) + 1) as f64 * 0.5, DVec3::AXES[(k + 2) % 3] * (d.below(4) + 1) as f64 * 0.5);
            let q = [p, p + u, p + u + v, p + v];
            m.draw(&(0..4).map(|i| (q[i], q[(i + 1) % 4])).collect::<Vec<_>>(), false);
            format!("rectangle {q:?}")
        }
        2 => {
            let (c, n, r) = (d.spot(), 6 + d.below(8), (d.below(4) + 1) as f64 * 0.25);
            let q = |i: usize| c + DVec3::new((i as f64 / n as f64 * std::f64::consts::TAU).cos() * r, (i as f64 / n as f64 * std::f64::consts::TAU).sin() * r, 0.0);
            m.draw(&(0..n).map(|i| (q(i), q((i + 1) % n))).collect::<Vec<_>>(), true);
            format!("circle {c} {n} {r}")
        }
        3 => {
            let (a, b) = (d.spot(), d.spot());
            m.draw(&[(a, b)], false);
            format!("line {a} {b}")
        }
        4..=8 => {
            let Some(f) = d.of(&faces) else { return String::new() };
            let by = [0.5, 1.0, -0.5, -1.0, -2.0, 0.37, -0.23][d.below(7)];
            let how = [Pull::Move, Pull::Move, Pull::Move, Pull::Keep, Pull::Stretch][d.below(5)];
            let r = m.push(f, by, how);
            format!("push {f} {by} {how:?} -> {r:?}")
        }
        9 => {
            let ids: HashSet<u32> = (0..=d.below(2)).filter_map(|_| d.of(&edges)).collect();
            m.erase_edges(&ids);
            format!("erase edges {ids:?}")
        }
        10 => {
            let f = d.of(&faces);
            m.erase_faces(f);
            format!("erase face {f:?}")
        }
        11 | 12 => {
            let (c, by) = (corners(m, d), d.step());
            m.translate(&c, by);
            format!("move {} by {by}", c.len())
        }
        13 => {
            let (c, by) = (corners(m, d), d.spin());
            m.transform(&c, &by);
            format!("turn {} by {by}", c.len())
        }
        14 => {
            let (c, s) = (corners(m, d), [DVec3::splat(0.5), DVec3::new(-1., 1., 1.), DVec3::new(1., 2., 1.)][d.below(3)]);
            m.transform(&c, &DAffine3::from_scale(s));
            format!("scale {} by {s}", c.len())
        }
        _ => {
            let c = corners(m, d);
            let all = m.faces().filter(|f| f.1.loops.iter().flatten().all(|v| c.contains(v))).map(|f| f.0).collect();
            let part = if d.below(2) == 0 { m.extract(&all, &HashSet::new()) } else { m.detach(&all, &HashSet::new()) };
            let by = if d.below(2) == 0 { DAffine3::from_translation(d.step()) } else { d.spin() };
            m.append(&part, &by);
            format!("copy {} by {by}", all.len())
        }
    }
}

/// The same for models that differ in nothing but the order and numbers of their parts.
pub fn digest(m: &Model) -> u64 {
    let p = |v: u32| (m.v(v) * 1e7).round().to_array().map(|x| x as i64);
    let hash = |mut all: Vec<String>| {
        all.sort();
        let mut h = DefaultHasher::new();
        all.hash(&mut h);
        h.finish()
    };
    let edge = |e: &Edge| format!("{:?} {} {} {} {}", [p(e.a), p(e.b)].iter().min().zip([p(e.a), p(e.b)].iter().max()), e.soft, e.curve, e.hidden, e.tag);
    let face = |f: &Face| {
        let mut loops: Vec<Vec<[i64; 3]>> = f.loops.iter().map(|l| l.iter().map(|v| p(*v)).collect()).collect();
        for l in &mut loops {
            let first = (0..l.len()).min_by_key(|i| l[*i]).unwrap();
            l.rotate_left(first);
        }
        loops[1..].sort();
        format!("{loops:?} {:?} {:?} {} {}", (f.n * 1e6).round().to_array().map(|x| x as i64), f.color, f.hidden, f.tag)
    };
    hash(m.edges().map(|e| edge(e.1)).chain(m.faces().map(|f| face(f.1))).chain(m.verts().map(|v| format!("{:?}", p(v.0)))).collect())
}

/// What is drawn and picked of a model.
fn picture(m: &Model) -> u64 {
    use crate::render::{Item, Scene};
    let mut m = m.clone();
    let some = |n: usize| (0..n as u32).filter(|i| i % 5 == 1).collect::<Vec<u32>>();
    let (faces, edges) = (some(m.faces().count()), some(m.edges().count()));
    m.hide_faces(faces.iter().copied().filter(|f| f % 2 == 0), 1);
    m.hide_edges(edges.iter().copied().filter(|f| f % 2 == 0), 1);
    let mut h = DefaultHasher::new();
    for i in 0..8 {
        let look = crate::doc::Look { cuts: if i > 5 { vec![Plane::new(DVec3::splat(1.7), DVec3::new(1., 2., 0.5).normalize())] } else { vec![] }, ..Default::default() };
        let mut s = Scene::new(1);
        (s.outlines, s.show_hidden, s.look) = (i & 1 > 0, i & 2 > 0, look);
        let xf = if i & 4 > 0 { DAffine3::from_scale(DVec3::new(-1., 2., 0.7)) } else { DAffine3::IDENTITY };
        let sel = faces.iter().map(|f| Item::Face(*f)).chain(edges.iter().map(|e| Item::Edge(*e))).collect();
        s.add(&m, &xf, if i == 3 { Some(Item::Inst(4)) } else { None }, &sel);
        (&s.tris, &s.lines, &s.curves).hash(&mut h);
        format!("{:?} {:?} {:?} {:?} {:?} {:?}", s.pick, s.verts, s.edges, s.own_verts, s.own_edges, s.bounds).hash(&mut h);
    }
    h.finish()
}

/// Prints what comes out of random work, for comparing two versions of the kernel. Each step
/// starts from a model written down by one of them, so that a difference stays in its step:
/// `SEEDS=1000 STEPS=/tmp/steps cargo test --release -- --ignored --nocapture digests`, where
/// the first run writes the file and the following ones read it.
#[test]
#[ignore = "prints"]
fn digests() {
    use std::io::{BufRead, Write};
    let show = |name: &str, m: &mut Model, d: &mut Dice| {
        let seen = picture(m);
        let what = work(m, d);
        let a = digest(m);
        println!("{name} {a:x} {seen:x} {} {what}", m.faces().count());
    };
    let path = std::env::var("STEPS").unwrap();
    if let Ok(f) = std::fs::File::open(&path) {
        for l in std::io::BufReader::new(f).lines() {
            let l = l.unwrap();
            let mut w = l.splitn(4, ' ');
            let (seed, i, dice, m) = (w.next().unwrap(), w.next().unwrap(), w.next().unwrap(), w.next().unwrap());
            let Ok(mut m) = Model::from_json(m) else { continue };
            show(&format!("{seed} {i}"), &mut m, &mut Dice(dice.parse().unwrap()));
        }
        return;
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let n = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(200);
    for seed in 0..n {
        let (mut m, mut d) = (Model::default(), Dice(seed));
        for i in 0..25 {
            writeln!(out, "{seed} {i} {} {}", d.0, serde_json::to_string(&m).unwrap()).unwrap();
            show(&format!("{seed} {i}"), &mut m, &mut d);
        }
    }
}
