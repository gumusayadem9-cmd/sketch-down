use super::super::tests::{count, cube, p, rect, ring, solid};
use super::*;
use glam::{DQuat, dvec3};

fn cuboid(lo: DVec3, size: DVec3) -> Model {
    let mut m = Model::default();
    rect(&mut m, 0., 0., size.x, size.y, 0.);
    raise(&mut m, size.z);
    placed(&m, &DAffine3::from_translation(lo))
}
/// Extrudes the only face upwards.
fn raise(m: &mut Model, h: f64) {
    let (f, n) = m.faces().map(|(i, f)| (i, f.n)).next().unwrap();
    m.push_pull(f, h * n.z.signum()).unwrap();
}
fn cylinder(r: f64, h: f64, n: usize) -> Model {
    let mut m = Model::default();
    let pts: Vec<DVec3> = (0..n).map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| p(c * r, s * r, 0.)).collect();
    ring(&mut m, &pts, true);
    raise(&mut m, h);
    m
}
/// An L with a square hole in its foot, 7 in volume for height 1.
fn angle(h: f64) -> Model {
    let mut m = Model::default();
    ring(&mut m, &[p(0., 0., 0.), p(4., 0., 0.), p(4., 2., 0.), p(1., 2., 0.), p(1., 3., 0.), p(0., 3., 0.)], false);
    raise(&mut m, h);
    rect(&mut m, 2., 0.5, 3.5, 1.5, h);
    let top = m.faces().find(|(_, f)| f.n.z > 0.5 && (m.area(f) - 1.5).abs() < 1e-9).unwrap().0;
    let _ = m.push_pull(top, -h);
    solid(&m, 7.5 * h);
    m
}
fn placed(m: &Model, xf: &DAffine3) -> Model {
    let mut m = m.clone();
    let all = m.verts().map(|v| v.0).collect();
    m.transform(&all, xf);
    m
}
fn at(x: f64, y: f64, z: f64) -> DAffine3 {
    DAffine3::from_translation(dvec3(x, y, z))
}
fn volume(m: &Model) -> f64 {
    m.faces().flat_map(|(_, f)| m.tris3(f)).map(|t| t[0].dot(t[1].cross(t[2]))).sum::<f64>() / 6.0
}
fn all(a: &Model, b: &Model) -> [Model; 4] {
    let (a, b) = (a.outward().unwrap(), b.outward().unwrap());
    let mut v = combine(&a, &b, &[Op::Union, Op::Intersect, Op::Subtract]).unwrap();
    v.extend(combine(&b, &a, &[Op::Subtract]).unwrap());
    v.try_into().unwrap()
}
/// All results, checked against each other.
fn sane(a: &Model, b: &Model) -> [Model; 4] {
    let r = all(a, b);
    let (va, vb) = (a.volume().unwrap(), b.volume().unwrap());
    let [u, i, x, y] = [0, 1, 2, 3].map(|k| volume(&r[k]));
    // What moving every face by the tolerance would change.
    let skin: f64 = [a, b].iter().flat_map(|m| m.faces().map(|(_, f)| m.area(f))).sum();
    let slack = EPS * skin;
    assert!((u + i - va - vb).abs() < slack, "{u} + {i} != {va} + {vb}");
    assert!((x + i - va).abs() < slack, "{x} + {i} != {va}");
    assert!((y + i - vb).abs() < slack, "{y} + {i} != {vb}");
    for m in &r {
        assert!(m.sound());
        assert!(m.faces().all(|(_, f)| m.area(f) > 0.0 && f.loops.iter().flatten().all(|&v| m.plane(f).contains(m.v(v)))));
        Model::from_json(&serde_json::to_string(m).unwrap()).unwrap();
    }
    r
}

#[test]
fn overlapping_boxes() {
    let (a, b) = (cube(), cuboid(p(1., 1., 1.), DVec3::splat(2.)));
    let [u, i, x, _] = sane(&a, &b);
    solid(&u, 15.);
    solid(&i, 1.);
    solid(&x, 7.);
    assert_eq!(count(&i), (8, 12, 6));
    assert_eq!(count(&x), (14, 21, 9));
    assert_eq!(count(&u), (20, 30, 12));
}

#[test]
fn flush_boxes_join_without_a_seam() {
    let a = cube();
    // End to end, and half way along the side.
    let [u, i, x, y] = sane(&a, &cuboid(p(2., 0., 0.), DVec3::splat(2.)));
    solid(&u, 16.);
    assert_eq!(count(&u), (8, 12, 6));
    assert!(i.is_empty());
    assert_eq!((count(&x), count(&y)), ((8, 12, 6), (8, 12, 6)));
    let [u, i, x, _] = sane(&a, &cuboid(p(2., 1., 0.), DVec3::splat(2.)));
    solid(&u, 16.);
    assert_eq!(count(&u), (16, 24, 10));
    assert!(i.is_empty());
    assert_eq!(count(&x), (8, 12, 6));
}

#[test]
fn shared_planes() {
    // Same base and top planes: a notch, not three stacked slabs.
    let (a, b) = (cube(), cuboid(p(1., 1., 0.), DVec3::splat(2.)));
    let [u, i, x, _] = sane(&a, &b);
    solid(&u, 14.);
    solid(&i, 2.);
    solid(&x, 6.);
    assert_eq!(count(&x), (12, 18, 8));
    assert_eq!(count(&u), (16, 24, 10));
    // The very same solid.
    let [u, i, x, y] = sane(&a, &a);
    solid(&u, 8.);
    solid(&i, 8.);
    assert_eq!(count(&u), (8, 12, 6));
    assert!(x.is_empty() && y.is_empty());
}

#[test]
fn apart_nested_and_holes() {
    let a = cuboid(DVec3::ZERO, DVec3::splat(4.));
    let inner = cuboid(DVec3::splat(1.), DVec3::splat(2.));
    let [u, i, x, y] = sane(&a, &inner);
    solid(&u, 64.);
    solid(&i, 8.);
    solid(&x, 56.);
    assert!(y.is_empty());
    assert_eq!(x.faces().count(), 12);
    solid(&x.without_voids(), 64.);
    // A void stays one however its faces were turned.
    let mut odd = x.clone();
    odd.faces().map(|f| f.0).collect::<Vec<_>>().into_iter().filter(|f| f % 3 == 0).for_each(|f| odd.reverse(f));
    solid(&odd.outward().unwrap(), 56.);
    // Something in the void stays there, and goes with it.
    let island = cuboid(DVec3::splat(1.5), DVec3::ONE);
    let [u, i, ..] = sane(&x, &island);
    solid(&u, 57.);
    assert!(i.is_empty());
    solid(&u.without_voids(), 64.);
    solid(&u.outward().unwrap(), 57.);

    let [u, i, x, _] = sane(&a, &cuboid(p(9., 0., 0.), DVec3::ONE));
    solid(&u, 65.);
    assert!(i.is_empty());
    solid(&x, 64.);
}

#[test]
fn drilled_through() {
    let a = cuboid(DVec3::ZERO, p(4., 4., 1.));
    let c = cylinder(1., 1., 24);
    let round = c.volume().unwrap();
    // Flush at both ends, sticking out, and ending inside.
    for (z, h, left) in [(0., 1., 1.), (-1., 3., 1.), (0.5, 3., 0.5)] {
        let drill = placed(&cylinder(1., h, 24), &at(2., 2., z));
        let [u, _, x, _] = sane(&a, &drill);
        solid(&x, 16. - round * left);
        assert_eq!(x.faces().count(), if left == 1. { 30 } else { 31 });
        let soft = x.edges().filter(|(_, e)| e.soft).count();
        assert_eq!(soft, 24, "the wall stays smooth");
        assert!(x.edges().filter(|(_, e)| e.soft).all(|(_, e)| !e.curve));
        if h == 1. {
            assert_eq!(count(&u), (8, 12, 6));
            let curved: Vec<u32> = x.edges().filter(|(_, e)| e.curve).map(|e| e.1.group).collect();
            assert_eq!(curved.len(), 48, "its rims stay circles");
            assert_eq!(curved.iter().collect::<HashSet<_>>().len(), 2);
        }
    }
}

#[test]
fn touching_in_an_edge_or_a_point() {
    let a = cube();
    for d in [p(2., 2., 0.), p(2., 2., 2.), p(2., 2., 1.)] {
        let [u, i, x, _] = sane(&a, &cuboid(d, DVec3::splat(2.)));
        assert!((volume(&u) - 16.).abs() < 1e-9 && u.faces().count() == 12);
        assert!(i.is_empty());
        solid(&x, 8.);
    }
    // A wedge whose edge lies in the top, and one standing on it with a corner.
    let tip = DAffine3::from_translation(p(1., 1., 2.));
    let wedge = placed(&cuboid(p(0., -0.5, 0.), DVec3::ONE), &(tip * DAffine3::from_rotation_y(-0.6)));
    sane(&a, &wedge);
    let corner = tip * DAffine3::from_quat(DQuat::from_rotation_arc(DVec3::ONE.normalize(), DVec3::Z));
    let [u, ..] = sane(&a, &placed(&cube(), &corner));
    assert!((volume(&u) - 16.).abs() < 1e-6);
}

#[test]
fn colours_and_drawn_lines_are_kept() {
    let (mut a, mut b) = (cube(), cuboid(p(1., 1., 1.), DVec3::splat(2.)));
    let (red, blue) = (Some([200, 0, 0].into()), Some([0, 0, 200].into()));
    a.faces().map(|f| f.0).collect::<Vec<_>>().into_iter().for_each(|f| a.paint(f, red));
    b.faces().map(|f| f.0).collect::<Vec<_>>().into_iter().for_each(|f| b.paint(f, blue));
    a.draw(&[(p(0.5, 0., 0.), p(0.5, 0., 2.))], false);
    let [u, _, x, _] = sane(&a, &b);
    assert_eq!(x.faces().filter(|(_, f)| f.color.front == blue).count(), 3);
    assert_eq!(x.faces().filter(|(_, f)| f.color.front == red).count(), 7);
    assert_eq!(u.faces().filter(|(_, f)| f.color.front == red).count(), 7);
    // Differently coloured faces in one plane stay apart.
    let mut c = cuboid(p(2., 0., 0.), DVec3::splat(2.));
    c.faces().map(|f| f.0).collect::<Vec<_>>().into_iter().for_each(|f| c.paint(f, blue));
    let [u, ..] = sane(&a, &c);
    assert_eq!(count(&u).2, 11);
}

#[test]
fn flaws() {
    let m = cube();
    assert_eq!(m.flaw(), None);
    assert_eq!(Model::default().flaw(), Some(Flaw::Empty));
    let mut open = m.clone();
    open.erase_faces([0]);
    assert!(matches!(open.flaw(), Some(Flaw::Open(e)) if e.len() == 4));
    let mut stray = m.clone();
    stray.draw(&[(p(2., 2., 2.), p(3., 3., 3.))], false);
    assert!(matches!(stray.flaw(), Some(Flaw::Open(e)) if e.len() == 1));
    let mut wall = m.clone();
    ring(&mut wall, &[p(0., 0., 0.), p(2., 2., 0.), p(2., 2., 2.), p(0., 0., 2.)], false);
    assert!(matches!(wall.flaw(), Some(Flaw::Crowded(_) | Flaw::Open(_))));
    // Two cubes put into one model without being cut along each other.
    let mut two = m.clone();
    let b = cuboid(p(1., 1., 1.), DVec3::splat(2.));
    let base = two.verts.len() as u32;
    two.verts.extend(&b.verts);
    b.edges().for_each(|(_, e)| _ = two.add_edge_like(e.a + base, e.b + base, *e));
    for (_, f) in b.faces() {
        let loops = f.loops.iter().map(|l| l.iter().map(|v| v + base).collect()).collect();
        two.faces.push(Some(Face { loops, ..f.clone() }));
    }
    assert!(matches!(two.flaw(), Some(Flaw::Crossing(f)) if f.len() == 6));
}

/// Small steps from a seed, so that failures can be repeated.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn around(&mut self, r: f64) -> DVec3 {
        dvec3(self.roll() - 0.5, self.roll() - 0.5, self.roll() - 0.5) * 2.0 * r
    }
    fn shape(&mut self) -> Model {
        match (self.roll() * 4.0) as usize {
            0 => cube(),
            1 => cylinder(1.0, 2.0, 12 + (self.roll() * 20.0) as usize),
            2 => angle(1.0 + self.roll()),
            _ => {
                let c = cylinder(0.5, 4.0, 12);
                let [_, _, x, _] = all(&cuboid(DVec3::splat(-1.), DVec3::splat(2.)), &placed(&c, &at(0.2, 0.1, -2.)));
                x
            }
        }
    }
}

#[test]
fn random_solids_at_awkward_angles() {
    let mut d = Dice(7);
    for k in 0..300 {
        let (a, b) = (d.shape(), d.shape());
        let turn = DQuat::from_axis_angle((d.around(1.0) + DVec3::X * 1e-3).normalize(), d.roll() * 6.0);
        let mirror = if d.roll() < 0.3 { -1.0 } else { 1.0 };
        let size = dvec3(mirror * (0.5 + d.roll()), 0.5 + d.roll(), 0.5 + d.roll());
        let b = placed(&b, &DAffine3::from_scale_rotation_translation(size, turn, d.around(1.5)));
        // Every third pair a few millimetres in size, where the tolerance begins to matter.
        let small = DAffine3::from_scale(DVec3::splat(if k % 3 == 0 { 0.01 } else { 1.0 }));
        let (a, b) = (placed(&a, &small), placed(&b, &small));
        let r = std::panic::catch_unwind(|| sane(&a, &b));
        assert!(r.is_ok(), "round {k}");
    }
}

/// On a grid, where nearly everything is flush with something.
#[test]
fn random_blocks_on_a_grid() {
    let mut d = Dice(3);
    let mut pile = cube();
    for k in 0..150 {
        let whole = |d: &mut Dice, n: f64| dvec3((d.roll() * n).floor(), (d.roll() * n).floor(), (d.roll() * n).floor());
        let (lo, size) = (whole(&mut d, 5.0), whole(&mut d, 3.0) + 1.0);
        let b = cuboid(lo, size);
        // Turned as a whole, so that no number is round.
        let turn = DAffine3::from_rotation_z(k as f64 * 0.37) * DAffine3::from_rotation_x(0.2);
        let [u, _, x, _] = sane_pile(&placed(&pile, &turn), &placed(&b, &turn));
        pile = if d.roll() < 0.6 { u } else { x };
        let same = turn.inverse();
        pile = placed(&pile, &same);
        // Blocks that meet in an edge only are no solid; start again.
        if pile.is_empty() || pile.flaw().is_some() {
            pile = cube();
        }
    }
}
fn sane_pile(a: &Model, b: &Model) -> [Model; 4] {
    let r = sane(a, b);
    for m in &r {
        let bad = m.faces().filter(|(_, f)| m.area(f) < 1e-3).count();
        assert_eq!(bad, 0, "slivers");
    }
    r
}

#[test]
fn nearly_touching() {
    let a = cube();
    for gap in [1e-7, 1e-6, 4e-6, 9e-6, 1.1e-5, 3e-5, 1e-4] {
        for s in [-1.0, 1.0] {
            sane(&a, &cuboid(p(2. + gap * s, 0.5, 0.5), DVec3::ONE));
            sane(&a, &cuboid(p(0.5, 0.5, 1. + gap * s), DVec3::ONE));
        }
    }
    for angle in [1e-7, 1e-6, 1e-5, 1e-4, 1e-3] {
        let t = at(1., 1., 2.) * DAffine3::from_rotation_y(angle) * at(-1., -1., 0.);
        sane(&a, &placed(&cube(), &t));
        sane(&a, &placed(&cube(), &(t * at(0.5, 0.5, -1.))));
    }
}

#[test]
#[ignore = "speed"]
fn speed_solid() {
    let a = cylinder(10., 20., 1000);
    let b = placed(&a, &(DAffine3::from_rotation_x(1.5) * at(1., 2., -10.)));
    let t = std::time::Instant::now();
    let r = all(&a, &b);
    println!("{:?}, {} faces", t.elapsed(), r[0].faces().count());
}
