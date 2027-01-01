//! Writing the visible model in the formats of other programs. Each format has a file of
//! its own; this one holds what they share.

pub mod dae;
pub mod drawing;
pub mod dxf;
pub mod glb;
mod hidden;
pub mod obj;
pub mod pdf;
pub mod stamp;
pub mod stl;
pub mod svg;

use crate::doc::{Node, Tree};
use crate::frame::{mirrored, normal_matrix};
use crate::look::Rgb;
use crate::material::{Id, Materials, Paint, Paints, Texture, Uv};
use crate::model::{Face, Model};
use glam::{DAffine3, DVec2, DVec3};
use std::collections::{HashMap, HashSet};

/// A written document: its own content and the pictures that go beside it.
pub struct Files {
    pub main: Vec<u8>,
    /// Relative paths, with `/` between their parts.
    pub beside: Vec<(String, Vec<u8>)>,
}

/// What unpainted faces look like elsewhere.
const PLAIN: Rgb = [252, 252, 250];

/// A paint in use, as other formats know it.
pub struct Coat<'a> {
    pub name: String,
    /// Only letters, digits and `_`; unique.
    pub code: String,
    pub rgb: Rgb,
    /// 0 to 1.
    pub alpha: f64,
    /// The picture and its file name, unique as well.
    pub texture: Option<(&'a Texture, String)>,
}

pub struct Coats<'a> {
    materials: &'a Materials,
    pub list: Vec<Coat<'a>>,
    known: HashMap<Option<Result<Rgb, Id>>, usize>,
}

impl<'a> Coats<'a> {
    pub fn new(materials: &'a Materials) -> Self {
        Self { materials, list: vec![], known: HashMap::new() }
    }
    /// The number of a paint, which is added when it is new.
    pub fn of(&mut self, p: Option<Paint>) -> usize {
        let known = |p: &Paint| match *p {
            Paint::Plain(c) => Some(Ok(c)),
            Paint::Material { id, .. } => self.materials.get(id).map(|m| Err(m.id)),
        };
        let key = p.as_ref().and_then(known);
        if let Some(&i) = self.known.get(&key) {
            return i;
        }
        let m = key.and_then(Result::err).and_then(|id| self.materials.get(id));
        let (name, rgb, alpha) = match (key, m) {
            (_, Some(m)) => (m.name.clone(), m.color, m.alpha as f64 / 255.0),
            (Some(Ok(c)), _) => (format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]), c, 1.0),
            _ => ("Default".into(), PLAIN, 1.0),
        };
        let code = unique(&ascii(&name), |c| self.list.iter().any(|x| x.code == c));
        let texture = m.and_then(|m| m.texture.as_ref()).map(|t| {
            let (stem, ext) = t.image.name.rsplit_once('.').unwrap_or((&t.image.name, "png"));
            let file = |s: &str| format!("{s}.{ext}");
            let taken = |s: &str| self.list.iter().any(|x| x.texture.as_ref().is_some_and(|t| t.1.eq_ignore_ascii_case(&file(s))));
            (t, file(&unique(&ascii(stem), taken)))
        });
        self.list.push(Coat { name, code, rgb, alpha, texture });
        self.known.insert(key, self.list.len() - 1);
        self.list.len() - 1
    }
    /// The pictures, to be put into a directory.
    pub fn pictures(&self, dir: &str) -> Vec<(String, Vec<u8>)> {
        self.list.iter().filter_map(|c| c.texture.as_ref()).map(|(t, name)| (format!("{dir}/{name}"), t.image.bytes.clone())).collect()
    }
}

/// Turkish letters lose their marks, everything else that is unusual becomes `_`.
pub fn ascii(s: &str) -> String {
    let plain = |c: char| match c {
        'ç' => 'c', 'ğ' => 'g', 'ı' => 'i', 'ö' => 'o', 'ş' => 's', 'ü' => 'u',
        'Ç' => 'C', 'Ğ' => 'G', 'İ' => 'I', 'Ö' => 'O', 'Ş' => 'S', 'Ü' => 'U',
        c if c.is_ascii_alphanumeric() => c,
        _ => '_',
    };
    let s: String = s.chars().map(plain).take(60).collect();
    if s.is_empty() { "_".into() } else { s }
}
fn unique(stem: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(stem.to_owned()).chain((2..).map(|k| format!("{stem}_{k}"))).find(|n| !taken(n)).unwrap_or_default()
}

/// The sides of a face to write: one that stands for both, which every format knows, or each
/// by itself where they look different. Tells how a side is painted and whether it is the back.
pub fn sides(p: Paints) -> impl Iterator<Item = (Option<Paint>, bool)> {
    std::iter::once((p.front, false)).chain((p.back != p.front && p.back.is_some()).then_some((p.back, true)))
}

/// A face's triangles, wound around its outward normal once `flip` tells that it is placed mirrored.
pub fn triangles(m: &Model, f: &Face, flip: bool) -> Vec<[u32; 3]> {
    let mut t = m.triangles(f);
    if flip {
        t.iter_mut().for_each(|t| t.swap(1, 2));
    }
    t
}

/// One contour without reflex corners, which every program can fill.
pub fn convex(m: &Model, f: &Face) -> bool {
    let [l] = &f.loops[..] else { return false };
    let n = l.len();
    (0..n).all(|i| {
        let [a, b, c] = [0, 1, 2].map(|k| m.v(l[(i + k) % n]));
        (b - a).cross(c - b).dot(f.n) > -1e-9
    })
}

/// Normals at corners of faces beside soft edges, by face and vertex. The others have the face's own.
pub fn smooth_normals(m: &Model) -> HashMap<(u32, u32), DVec3> {
    let mut out: HashMap<(u32, u32), DVec3> = HashMap::new();
    if !m.edges().any(|(_, e)| e.soft) {
        return out;
    }
    for (e, fs) in m.edge_faces() {
        let (Some(e), &[f, g]) = (m.edge(e).filter(|e| e.soft), &fs[..]) else { continue };
        let [nf, ng] = [f, g].map(|x| m.face(x).unwrap().n);
        for (x, nx, ny) in [(f, nf, ng), (g, ng, nf)] {
            for v in [e.a, e.b] {
                *out.entry((x, v)).or_insert(nx) += ny * nx.dot(ny).signum();
            }
        }
    }
    out.iter_mut().for_each(|(k, n)| *n = n.normalize_or(m.face(k.0).unwrap().n));
    out
}

/// Where the corners of a face lie on its picture, one copy of which is 1 × 1.
pub fn places(f: &Face, p: Option<Paint>, t: &Texture) -> impl Fn(DVec3) -> DVec2 + use<> {
    let uv = p.and_then(Paint::uv).map_or_else(|| Uv::aligned(f.n), |uv| uv.on(f.n));
    let size = DVec2::from(t.size);
    move |q| uv.at(q) / size
}

/// Visible edges, as pairs of vertices. Of those beside faces, only when `all`.
pub fn lines(n: &Node, all: bool) -> Vec<[u32; 2]> {
    let m = n.model;
    let used: HashSet<u32> = if all { HashSet::new() } else { m.edge_faces().into_keys().collect() };
    m.edges().filter(|(i, e)| n.draws(e) && !used.contains(i)).map(|(_, e)| [e.a, e.b]).collect()
}

/// Visits every node where it appears in the world, with the name of the outermost group around it.
pub fn placed<'t>(t: &'t Tree<'_>, f: &mut dyn FnMut(&'t Node<'t>, DAffine3, &'t str)) {
    let mut todo = vec![(0, t.at, "")];
    while let Some((i, xf, name)) = todo.pop() {
        let n = &t.nodes[i];
        f(n, xf, name);
        // Backwards, so that they come in their order.
        todo.extend(n.children.iter().rev().map(|(c, x)| (*c, xf * *x, if name.is_empty() { t.nodes[*c].name } else { name })));
    }
}

/// Whether everything with faces is a closed solid, as 3D printing needs.
pub fn all_closed(t: &Tree) -> bool {
    t.nodes.iter().all(|n| n.model.faces().next().is_none() || n.model.volume().is_some() && n.faces().count() == n.model.faces().count())
}

/// Triangles in the world with their normals.
pub fn world_triangles(t: &Tree) -> Vec<(DVec3, [DVec3; 3])> {
    let mut out = vec![];
    placed(t, &mut |n, xf, _| {
        let (flip, normals) = (mirrored(&xf), normal_matrix(&xf));
        for (_, f, _) in n.faces() {
            let normal = (normals * f.n).normalize_or_zero();
            out.extend(triangles(n.model, f, flip).into_iter().map(|t| (normal, t.map(|v| xf.transform_point3(n.model.v(v))))));
        }
    });
    out
}

/// A picture of four bytes per pixel as a PNG file.
pub fn png(size: [u32; 2], px: &[u8]) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_raw(size[0], size[1], px.to_vec())?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// sRGB to linear light, 0 to 1.
pub fn linear(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
/// The other way.
pub fn encoded(l: f64) -> u8 {
    let c = if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (c * 255.0).round() as u8
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::doc::{Doc, Inst};
    use crate::material::{Material, stock};
    use glam::{DQuat, dvec3};
    use std::sync::Arc;

    fn outline(m: &mut Model, pts: &[DVec3], curve: bool) {
        m.draw(&(0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect::<Vec<_>>(), curve);
    }
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> [DVec3; 4] {
        [dvec3(x0, y0, z), dvec3(x1, y0, z), dvec3(x1, y1, z), dvec3(x0, y1, z)]
    }
    /// The face that `f` holds for.
    fn face(m: &Model, f: impl Fn(&Face) -> bool) -> u32 {
        m.faces().find(|x| f(x.1)).unwrap().0
    }

    /// Everything a format may have to cope with: a brick block with a round hole through
    /// it, a loose edge, a component with a clear part used straight and mirrored, a
    /// painted group within it. Returns the volume too.
    pub fn sample() -> (Doc, f64) {
        let mut d = Doc::default();
        outline(&mut d.model, &rect(0., 0., 4., 3., 0.), false);
        let f = d.model.faces().next().unwrap().0;
        d.model.push_pull(f, 2.);
        let round: Vec<DVec3> = (0..24).map(|i| dvec3(2., 1.5, 2.) + DQuat::from_rotation_z(i as f64 * std::f64::consts::TAU / 24.) * DVec3::X).collect();
        outline(&mut d.model, &round, true);
        let lid = face(&d.model, |f| f.loops.len() == 1 && f.loops[0].len() == 24);
        let hole = d.model.area(d.model.face(lid).unwrap()) * 2.;
        d.model.push_pull(lid, -2.);
        let front = face(&d.model, |f| f.n.y < -0.9 && f.loops[0].len() == 4);
        d.paint_faces(&HashSet::from([front]), Some(Paint::of(1)), None);
        d.model.draw(&[(dvec3(6., 0., 0.), dvec3(6., 0., 3.))], false);

        let mut part = Doc::default();
        outline(&mut part.model, &rect(0., 0., 1., 2., 0.), false);
        let f = part.model.faces().next().unwrap().0;
        part.model.push_pull(f, 1.);
        let mut glass = Material::new("Açık cam & <mavi>".into(), [90, 140, 200]);
        glass.alpha = 102;
        let clear = Paint::of(glass.id);
        Arc::make_mut(&mut part.materials).add(Arc::new(glass));
        let top = face(&part.model, |f| f.n.z > 0.9);
        part.paint_faces(&HashSet::from([top]), Some(clear), None);
        outline(&mut part.model, &rect(3., 0., 4., 1., 0.), false);
        let f = face(&part.model, |f| part.model.v(f.loops[0][0]).x > 2.);
        part.model.push_pull(f, 1.);
        let inner: HashSet<u32> = part.model.faces().filter(|(_, f)| part.model.v(f.loops[0][0]).x > 2.).map(|f| f.0).collect();
        part.make_group(&inner, &HashSet::new(), &HashSet::new(), false, "İç grup");
        part.insts[0].color = Some([200, 30, 40].into());
        let faces = part.model.faces().map(|f| f.0).collect();
        part.make_group(&faces, &HashSet::new(), &HashSet::from([0]), true, "Kapı \"A\"");

        let clip = part.copy(&HashSet::new(), &HashSet::new(), &HashSet::from([0]));
        let by = DAffine3::from_translation(dvec3(0., 6., 0.));
        d.paste(&clip, &by).unwrap();
        let i = d.insts[0];
        let mirrored = DAffine3::from_scale_rotation_translation(dvec3(-1., 1., 1.), DQuat::from_rotation_z(0.5), dvec3(9., 6., 0.));
        d.insts.push(Inst { xf: mirrored, ..i });
        assert!(stock::get(1).is_some() && d.materials.textured().count() == 1);
        (d, 24. - hole + 2. * 3.)
    }

    #[test]
    fn codes_and_file_names_are_unique() {
        assert_eq!(ascii("Ağaç İşi 1"), "Agac_Isi_1");
        let mut all = Materials::default();
        let brick = (**stock::get(1).unwrap()).clone();
        for name in ["Çam", "Cam", "cam/../x"] {
            all.add(Arc::new(Material { id: crate::material::new_id(), name: name.into(), ..brick.clone() }));
        }
        let ids: Vec<_> = all.iter().map(|m| Paint::of(m.id)).collect();
        let mut c = Coats::new(&all);
        let n: Vec<usize> = ids.iter().chain(&ids).map(|p| c.of(Some(*p))).collect();
        assert_eq!(n, [0, 1, 2, 0, 1, 2]);
        // Unpainted, and painted with something that is gone.
        assert_eq!((c.of(None), c.of(Some(Paint::of(5)))), (3, 3));
        assert_eq!(c.list.iter().map(|c| &c.code[..]).collect::<Vec<_>>(), ["Cam", "Cam_2", "cam____x", "Default"]);
        let files: Vec<String> = c.pictures("dir").into_iter().map(|p| p.0).collect();
        assert_eq!(files, ["dir/brick.png", "dir/brick_2.png", "dir/brick_3.png"]);
    }

    #[test]
    fn colours_are_written_as_shown() {
        let (d, _) = sample();
        let f = obj::write(&d.tree(), "x");
        let lib = String::from_utf8(f.beside.iter().find(|b| b.0 == "x.mtl").unwrap().1.clone()).unwrap();
        assert!(lib.contains("Kd 0.7843 0.1176 0.1569\nd 1.0000"), "{lib}");
        assert!(lib.contains("d 0.4000") && lib.contains("map_Kd x/brick.png"));
        assert!((linear(255) - 1.).abs() < 1e-12 && (linear(188) - 0.5028).abs() < 1e-3 && linear(0) == 0.);
    }

    #[test]
    fn writes_samples() {
        let (d, _) = sample();
        let Some(dir) = std::env::var_os("SAMPLES").map(std::path::PathBuf::from) else { return };
        let t = d.tree();
        for (ext, f) in [
            ("dae", dae::write(&t, "s")), ("obj", obj::write(&t, "s")),
            ("glb", Files { main: glb::write(&t), beside: vec![] }), ("stl", Files { main: stl::write(&t), beside: vec![] }),
            ("dxf", Files { main: dxf::write(&t, crate::units::Unit::Cm), beside: vec![] }),
        ] {
            std::fs::write(dir.join("s").with_extension(ext), f.main).unwrap();
            for (n, b) in f.beside { let p = dir.join(n); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, b).unwrap(); }
        }
        std::fs::write(dir.join("s.skd"), d.to_json().unwrap()).unwrap();
    }
}
