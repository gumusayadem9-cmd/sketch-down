use super::build::{Options, Report, build};
use super::*;
use crate::doc::Doc;
use crate::export::{self, tests::sample};
use crate::units::Unit;

fn options(unit: f64, up: Up) -> Options {
    Options { unit, up, merge: true, soften: true }
}
fn load(kind: Kind, b: &[u8], beside: &Beside) -> Result<(Doc, Report), Trouble> {
    let raw = read(kind, b, beside, &Progress::default())?;
    let o = options(raw.unit.unwrap_or(1.0), raw.up);
    build(raw, &o, &Progress::default())
}
fn volume(d: &Doc) -> f64 {
    export::world_triangles(&d.tree()).iter().map(|(_, t)| t[0].dot(t[1].cross(t[2]))).sum::<f64>() / 6.0
}
/// Counts of the whole model as seen, copies included.
fn seen(d: &Doc) -> [usize; 2] {
    let all = d.flat();
    let edges = all.iter().flat_map(|(m, _)| m.edges()).filter(|(_, e)| e.visible());
    [all.iter().map(|(m, _)| m.faces().count()).sum(), edges.count()]
}
fn bounds(d: &Doc) -> (DVec3, DVec3) {
    let all: Vec<DVec3> = d.flat().iter().flat_map(|(m, xf)| m.verts().map(|v| xf.transform_point3(v.1)).collect::<Vec<_>>()).collect();
    (all.iter().copied().reduce(DVec3::min).unwrap(), all.iter().copied().reduce(DVec3::max).unwrap())
}
/// A directory of its own, removed at the end.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("sketch-down-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn put(&self, name: &str, b: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b).unwrap();
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn all_formats(d: &Doc) -> Vec<(Kind, Vec<u8>)> {
    let t = d.tree();
    vec![
        (Kind::Dae, export::dae::write(&t, "s").main),
        (Kind::Obj, export::obj::write(&t, "s").main),
        (Kind::Glb, export::glb::write(&t)),
        (Kind::Stl, export::stl::write(&t)),
        (Kind::Dxf, export::dxf::write(&t, Unit::Cm)),
    ]
}

#[test]
fn what_is_exported_comes_back() {
    let (d, want) = sample();
    let dir = Dir::new("trip");
    for f in [export::dae::write(&d.tree(), "s"), export::obj::write(&d.tree(), "s")] {
        f.beside.iter().for_each(|(n, b)| _ = dir.put(n, b));
    }
    let beside = Beside::new(&dir.0.join("s.obj"));
    for (kind, b) in all_formats(&d) {
        let raw = read(kind, &b, &beside, &Progress::default()).unwrap();
        assert!(raw.skipped.is_empty(), "{kind:?} {:?}", raw.skipped);
        let unit = raw.unit.unwrap_or(if kind == Kind::Stl { 0.001 } else { 1.0 });
        let up = raw.up;
        let (back, r) = build(raw, &options(unit, up), &Progress::default()).unwrap();
        let back = Doc::from_json(&back.to_json().unwrap()).unwrap();
        assert!((volume(&back) - want).abs() < 1e-4, "{kind:?}: {} for {want}", volume(&back));
        let (a, b) = (bounds(&back), bounds(&d));
        // Only some formats have room for the loose edge.
        assert!(a.0.distance(b.0) < 1e-4 && (a.1 - b.1).truncate().length() < 1e-4, "{kind:?} {a:?} {b:?}");
        assert_eq!(seen(&back)[0], seen(&d)[0], "{kind:?} {r:?}");
        if matches!(kind, Kind::Dae | Kind::Obj | Kind::Dxf) {
            assert_eq!(seen(&back)[1], seen(&d)[1], "{kind:?} {r:?}");
        }
        assert_eq!(r.closed, if kind == Kind::Dae || kind == Kind::Glb { 3 } else { 5 }, "{kind:?}");
        if matches!(kind, Kind::Dae | Kind::Obj | Kind::Glb) {
            let t = back.materials.textured().next().expect("a picture").1;
            assert!((t.size[0] - crate::material::stock::get(1).unwrap().texture.as_ref().unwrap().size[0]).abs() < 1e-3, "{kind:?} {:?}", t.size);
            let glass = back.materials.iter().find(|m| m.alpha == 102).expect("glass");
            assert_eq!(glass.color, [90, 140, 200]);
        }
        if kind == Kind::Dae {
            assert_eq!(back.tally(), d.tally());
            let door = back.tree().nodes.iter().filter(|n| n.name.starts_with("Kapı \"A\"")).count();
            assert_eq!(door, 1);
        }
    }
}

#[test]
fn pictures_lie_where_they_did() {
    let (d, _) = sample();
    let (back, _) = load(Kind::Glb, &export::glb::write(&d.tree()), &Beside::nowhere()).unwrap();
    let place = |d: &Doc| {
        let t = d.tree();
        let f = t.nodes.iter().flat_map(|n| n.model.faces()).find(|(_, f)| f.color.front.and_then(|c| d.materials.get(c.id()?)?.texture.as_ref()).is_some()).unwrap().1.clone();
        let uv = f.color.front.unwrap().uv().unwrap_or_else(|| crate::material::Uv::aligned(f.n)).on(f.n);
        [DVec3::ZERO, DVec3::new(1.3, 0., 0.7)].map(|p| uv.at(p))
    };
    let (a, b) = (place(&d), place(&back));
    assert!(a[0].distance(b[0]) < 1e-3 && a[1].distance(b[1]) < 1e-3, "{a:?} {b:?}");
}

fn ascii_stl(tris: &[[[f64; 3]; 3]]) -> Vec<u8> {
    let mut s = String::from("solid x\n");
    for t in tris {
        s += "facet normal 0 0 0\n outer loop\n";
        t.iter().for_each(|v| s += &format!("  vertex {} {} {}\n", v[0], v[1], v[2]));
        s += " endloop\nendfacet\n";
    }
    (s + "endsolid x\n").into_bytes()
}

#[test]
fn triangles_become_faces_with_holes_and_outward_normals() {
    // A cube whose triangles turn in any direction, one of them given twice and one without area.
    let c = |i: usize| [(i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2 & 1) as f64];
    let quads = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    let mut t = vec![];
    for q in quads {
        t.push([c(q[0]), c(q[1]), c(q[2])]);
        t.push([c(q[3]), c(q[2]), c(q[0])]);
    }
    t.push([c(1), c(0), c(3)]);
    t.push([c(0), c(0), c(3)]);
    let (d, r) = load(Kind::Stl, &ascii_stl(&t), &Beside::nowhere()).unwrap();
    assert_eq!((r.faces, r.edges, r.dropped, r.closed, r.joined), (6, 12, 2, 1, 6));
    assert!((volume(&d) - 1.).abs() < 1e-9);

    // Without merging they stay as they are.
    let raw = read(Kind::Stl, &ascii_stl(&t), &Beside::nowhere(), &Progress::default()).unwrap();
    let o = Options { merge: false, ..options(1., Up::Z) };
    assert_eq!(build(raw, &o, &Progress::default()).unwrap().1.faces, 12);

    // A frame: eight triangles round a hole.
    let obj = b"v 0 0 0\nv 3 0 0\nv 3 0 -3\nv 0 0 -3\nv 1 0 -1\nv 2 0 -1\nv 2 0 -2\nv 1 0 -2\n\
        f 1 2 6\nf 1 6 5\nf 2 3 7\nf 2 7 6\nf 3 4 8\nf 3 8 7\nf 4 1 5\nf -5 -4 -1";
    let (d, _) = load(Kind::Obj, obj, &Beside::nowhere()).unwrap();
    let m = &d.model;
    let f = m.faces().next().unwrap().1;
    assert_eq!((m.faces().count(), f.loops.len(), f.loops[0].len()), (1, 2, 4));
    assert!((m.area(f) - 8.).abs() < 1e-9 && f.n.z.abs() > 0.99);
}

#[test]
fn corners_on_a_straight_side_go_unless_something_hangs_on_them() {
    let obj = b"v 0 0 0\nv 1 0 0\nv 2 0 0\nv 2 0 -2\nv 0 0 -2\nv 2 0 -1\nv 3 0 -1\nf 1 2 5\nf 2 3 6\nf 2 6 4\nf 2 4 5\nl 6 7\n";
    let (d, r) = load(Kind::Obj, obj, &Beside::nowhere()).unwrap();
    assert_eq!((r.faces, r.edges), (1, 6));
    assert_eq!(d.model.faces().next().unwrap().1.loops[0].len(), 5);
}

#[test]
fn bent_polygons_and_bow_ties_are_split() {
    let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 -1\nv 0 0 -1\nf 1 2 3 4\n";
    let (d, r) = load(Kind::Obj, obj, &Beside::nowhere()).unwrap();
    assert_eq!(r.faces, 2);
    assert!(d.model.faces().all(|(_, f)| f.loops[0].len() == 3));
}

#[test]
fn libraries_and_pictures_are_read_from_the_same_directory_only() {
    let dir = Dir::new("paths");
    let png = crate::material::stock::get(1).unwrap().texture.as_ref().unwrap().image.bytes.clone();
    dir.put("secret.png", &png);
    dir.put("in/maps/wall 1.png", &png);
    dir.put("in/a b.mtl", b"newmtl m\nKd 1 0.5 0\nmap_Kd -s 1 1 1 -o 0 0 maps\\wall 1.png\nnewmtl n\nmap_Kd ../secret.png\n");
    let file = dir.put("in/x.obj", b"mtllib a b.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nusemtl m\nf 1 2 3\nusemtl n\nf 1 2 4\n");
    let raw = read_file(&file, &Progress::default()).unwrap();
    assert!(raw.materials[0].picture.is_some() && raw.materials[1].picture.is_none());
    assert_eq!(raw.skipped["missing pictures"], 1);
    let b = Beside::new(&file);
    for name in ["../secret.png", "/etc/passwd", "..\\secret.png", "file:///etc/passwd", "", ".", "maps", "C:\\secret.png"] {
        assert!(b.read(name).is_none(), "{name}");
    }
    assert!(b.read("C:\\Users\\x\\a b.mtl").is_some() && b.read("./maps//wall 1.png").is_some());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.0.join("secret.png"), dir.0.join("in/link.png")).unwrap();
        assert!(b.read("link.png").is_none());
    }
}

const DAE: &str = r##"<?xml version="1.0"?><COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
<asset><unit meter="0.0254" name="inch"/><up_axis>Z_UP</up_axis></asset>
<library_visual_scenes><visual_scene id="V"><node name="SketchUp">
 <instance_geometry url="#G"><bind_material><technique_common><instance_material symbol="A" target="#M"/></technique_common></bind_material></instance_geometry>
 <node name="instance_0"><matrix>1 0 0 100 0 1 0 0 0 0 1 0 0 0 0 1</matrix><instance_node url="#N"/></node>
 <node name="instance_1"><matrix>-1 0 0 300 0 1 0 0 0 0 1 0 0 0 0 1</matrix><instance_node url="#N"/></node>
</node></visual_scene></library_visual_scenes>
<library_nodes><node id="N" name="Masa"><instance_geometry url="#G"/><instance_node url="#L"/></node>
<node id="L" name="Loop"><instance_geometry url="#G"/><node><instance_node url="#N"/><instance_node url="#L"/></node></node></library_nodes>
<library_geometries><geometry id="G"><mesh>
 <source id="P"><float_array count="24">0 0 0 30 0 0 30 30 0 0 30 0 10 10 0 20 10 0 20 20 0 10 20 0</float_array><technique_common><accessor count="8" source="#x" stride="3"/></technique_common></source>
 <source id="Q"><float_array count="6">0 0 1 0 0 -1</float_array><technique_common><accessor count="2" source="#x" stride="3"/></technique_common></source>
 <vertices id="W"><input semantic="POSITION" source="#P"/></vertices>
 <polygons count="1" material="A"><input offset="0" semantic="VERTEX" source="#W"/><input offset="1" semantic="NORMAL" source="#Q"/>
  <ph><p>0 0 1 0 2 0 3 0</p><h>4 0 5 0 6 0 7 0</h></ph><ph><p>3 1 2 1 1 1 0 1</p><h>4 1 5 1 6 1 7 1</h></ph></polygons>
 <lines count="8"><input offset="0" semantic="VERTEX" source="#W"/><p>0 1 1 2 2 3 3 0 4 5 5 6 6 7 7 4</p></lines>
</mesh></geometry></library_geometries>
<library_materials><material id="M" name="K&#x131;rm&#x131;z&#x131;"><instance_effect url="#E"/></material></library_materials>
<library_effects><effect id="E"><profile_COMMON><technique sid="C"><lambert><diffuse><color>1 0.2 0 1</color></diffuse><transparent opaque="A_ONE"><color>1 1 1 0.5</color></transparent></lambert></technique></profile_COMMON></effect></library_effects>
<scene><instance_visual_scene url="#V"/></scene></COLLADA>"##;

#[test]
fn sketchup_files_keep_components_holes_and_materials() {
    let (d, r) = load(Kind::Dae, DAE.as_bytes(), &Beside::nowhere()).unwrap();
    // The definition that contains itself is cut open.
    let t = d.tree();
    assert!(t.nodes.iter().any(|n| n.name == "Masa") && d.insts.len() == 2);
    let f = d.model.faces().next().unwrap().1;
    assert_eq!((d.model.faces().count(), f.loops.len()), (1, 2));
    assert!((d.model.area(f) - 800. * 0.0254 * 0.0254).abs() < 1e-9 && f.n.z > 0.9);
    let m = d.materials.get(f.color.front.unwrap().id().unwrap()).unwrap();
    assert_eq!((&m.name[..], m.color, m.alpha), ("Kırmızı", [255, 51, 0], 128));
    assert!(r.dropped >= 1);
    assert!((bounds(&d).1.x - 300. * 0.0254).abs() < 1e-9);
}

#[test]
fn xml_entities_are_refused() {
    let bomb = format!("<?xml version=\"1.0\"?><!DOCTYPE COLLADA [<!ENTITY a \"xxxxxxxxxx\"><!ENTITY b \"&a;&a;\">]>{}", &DAE[21..]);
    assert_eq!(load(Kind::Dae, bomb.as_bytes(), &Beside::nowhere()).err(), Some(Trouble::Damaged));
    let deep = format!("<COLLADA>{}{}</COLLADA>", "<node>".repeat(200_000), "</node>".repeat(200_000));
    assert_eq!(load(Kind::Dae, deep.as_bytes(), &Beside::nowhere()).err(), Some(Trouble::Damaged));
}

#[test]
fn copies_of_copies_cannot_fill_the_memory() {
    // Thirty blocks, each holding ten of the next.
    let mut s = String::from("0\nSECTION\n2\nBLOCKS\n");
    for i in 0..30 {
        s += &format!("0\nBLOCK\n2\nB{i}\n");
        (0..10).for_each(|_| s += &format!("0\nINSERT\n2\nB{}\n", i + 1));
        s += "0\nLINE\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDBLK\n";
    }
    s += "0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nB0\n0\nENDSEC\n0\nEOF\n";
    assert_eq!(load(Kind::Dxf, s.as_bytes(), &Beside::nowhere()).err(), Some(Trouble::TooLarge));
}

/// Pairs of a drawing with these entities.
fn dxf(head: &str, blocks: &str, entities: &str) -> Vec<u8> {
    let sec = |name: &str, s: &str| {
        let pairs: String = s.split_whitespace().map(|w| format!("{w}\n")).collect();
        format!("0\nSECTION\n2\n{name}\n{pairs}0\nENDSEC\n")
    };
    (sec("HEADER", head) + &sec("BLOCKS", blocks) + &sec("ENTITIES", entities) + "0\nEOF\n").into_bytes()
}

#[test]
fn drawings_keep_curves_and_blocks() {
    let b = dxf(
        "9 $INSUNITS 70 4",
        "0 BLOCK 2 Kap\u{131} 10 100 20 0 0 LINE 10 100 20 0 11 1100 21 0 0 ENDBLK",
        "0 LWPOLYLINE 90 4 70 1 10 0 20 0 10 2000 20 0 42 1 10 2000 20 1000 10 0 20 1000 \
         0 CIRCLE 10 5000 20 0 40 500 \
         0 ARC 10 0 20 0 40 1000 50 90 51 180 210 0 220 0 230 -1 \
         0 INSERT 2 KAP\u{131} 10 0 20 3000 50 90 41 2 70 3 44 500 \
         0 TEXT 1 x 0 TEXT 1 y 0 LINE 67 1 10 0 20 0 11 9 21 9",
    );
    let raw = read(Kind::Dxf, &b, &Beside::nowhere(), &Progress::default()).unwrap();
    assert_eq!((raw.unit, raw.skipped["TEXT"]), (Some(0.001), 2));
    let (d, _) = build(raw, &options(0.001, Up::Z), &Progress::default()).unwrap();
    let m = &d.model;
    let (lo, hi) = m.bounds().unwrap();
    // The bulge of 1 is a half circle to the right; the mirrored arc is in the first quadrant.
    assert!((hi.x - 5.5).abs() < 1e-6 && lo.x.abs() < 1e-6 && (m.edges().filter(|(_, e)| !e.curve).count()) == 3, "{lo} {hi}");
    let half = m.edges().filter(|(_, e)| e.curve).map(|(_, e)| m.v(e.a).x.max(m.v(e.b).x)).filter(|x| *x < 3.).fold(0., f64::max);
    assert!((half - 2.5).abs() < 1e-3, "{half}");
    assert_eq!(d.insts.len(), 3);
    assert!((bounds(&d).1.y - 6.).abs() < 1e-6, "{:?}", bounds(&d));
}

#[test]
fn old_turkish_files_keep_their_letters() {
    let mut b = dxf("9 $DWGCODEPAGE 3 ANSI_1254", "0 BLOCK 2 # 0 LINE 10 0 11 1 0 ENDBLK", "0 INSERT 2 # 0 INSERT 2 # 10 5");
    b = b.iter().flat_map(|c| if *c == b'#' { vec![0xDE, 0xFD, 0xF0] } else { vec![*c] }).collect();
    let raw = read(Kind::Dxf, &b, &Beside::nowhere(), &Progress::default()).unwrap();
    assert_eq!(raw.defs[1].name, "Şığ");
}

#[test]
fn a_spline_ends_where_it_should() {
    let b = dxf("", "", "0 SPLINE 71 3 40 0 40 0 40 0 40 0 40 1 40 1 40 1 40 1 10 0 20 0 10 1 20 2 10 3 20 2 10 4 20 0 0 SPLINE 71 3 11 0 21 0 11 1 21 1");
    let (d, _) = load(Kind::Dxf, &b, &Beside::nowhere()).unwrap();
    let (lo, hi) = bounds(&d);
    assert!(lo.length() < 1e-9 && (hi - DVec3::new(4., 1.5, 0.)).length() < 1e-9, "{hi}");
}

#[test]
fn far_away_drawings_are_moved_closer() {
    let b = dxf("", "", "0 LINE 10 500000 20 4200000 11 500010 21 4200000");
    let (d, r) = load(Kind::Dxf, &b, &Beside::nowhere()).unwrap();
    assert!(r.moved.unwrap() > 4e6 && bounds(&d).1.length() < 20.);
}

/// A small generator, so that failures can be repeated.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn damaged_files_do_no_harm() {
    let (d, _) = sample();
    let mut files = all_formats(&d);
    files.push((Kind::Dae, DAE.as_bytes().to_vec()));
    files.push((Kind::Stl, ascii_stl(&[[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]], [[0., 0., 0.], [0., 1., 0.], [0., 0., 1.]]])));
    files.push((
        Kind::Dxf,
        dxf(
            "9 $INSUNITS 70 4",
            "0 BLOCK 2 A 10 1 20 0 0 LINE 10 1 20 0 11 2 21 0 0 INSERT 2 B 0 ENDBLK 0 BLOCK 2 B 0 CIRCLE 40 2 0 ENDBLK",
            "0 LWPOLYLINE 90 3 70 1 10 0 20 0 10 2 20 0 42 1 10 2 20 1 0 INSERT 2 A 41 2 70 3 71 2 44 5 0 ELLIPSE 11 3 40 0.5 42 6 \
             0 SPLINE 71 2 40 0 40 0 40 0 40 1 40 1 40 1 10 0 20 0 10 1 20 2 10 3 20 2 \
             0 POLYLINE 70 64 0 VERTEX 70 192 10 0 20 0 0 VERTEX 70 192 10 1 20 0 0 VERTEX 70 192 10 1 20 1 0 VERTEX 70 128 71 1 72 2 73 -3 0 SEQEND \
             0 POLYLINE 70 16 71 2 72 2 0 VERTEX 70 64 10 0 20 0 0 VERTEX 70 64 10 1 20 0 0 VERTEX 70 64 10 0 20 1 0 VERTEX 70 64 10 1 20 1 30 1 0 SEQEND",
        ),
    ));
    let rounds = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(60);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ rounds as u64);
    let words: [&[u8]; 12] = [b"-1", b"99999999999", b"nan", b"1e308", b"0", b"inf", b"-0.0000001", b"<", b"\xFF\xFF\xFF\xFF", b"\0\0\0\0", b"\n", b"2"];
    for (kind, b) in files {
        assert!(load(kind, &b, &Beside::nowhere()).is_ok(), "{kind:?}");
        for i in 0..rounds {
            let mut c = b.clone();
            for _ in 0..1 + dice.roll(4) {
                let at = dice.roll(c.len());
                match dice.roll(if i % 3 == 0 { 5 } else { 4 }) {
                    0 => c[at] = dice.roll(256) as u8,
                    1 => c[at] ^= 1 << dice.roll(8),
                    2 => {
                        let w = words[dice.roll(words.len())];
                        let to = (at + w.len()).min(c.len());
                        c.splice(at..to, w.iter().copied());
                    }
                    3 => {
                        let (from, n) = (dice.roll(c.len()), dice.roll(200));
                        let piece = c[from..(from + n).min(c.len())].to_vec();
                        c.splice(at..at, piece);
                    }
                    _ => c.truncate(at.max(1)),
                }
            }
            if let Ok((d, _)) = load(kind, &c, &Beside::nowhere()) {
                // What came through must be sound: it can be saved, opened and exported.
                let again = Doc::from_json(&d.to_json().unwrap());
                assert!(again.is_ok(), "{kind:?} {:?}", again.err());
                export::glb::write(&d.tree());
            }
        }
    }
}

#[test]
fn both_sides_of_a_face_come_back() {
    use crate::material::{Paint, Paints, Uv};
    let red = Some(Paint::Plain([200, 30, 40]));
    let brick = Paint::of(1).placed(Uv::aligned(-DVec3::Z));
    for p in [Paints { front: red, back: Some(brick) }, Paints { front: None, back: red }] {
        let mut d = Doc::default();
        let c = [[0., 0., 0.], [2., 0., 0.], [2., 1., 0.], [0., 1., 0.]].map(DVec3::from);
        d.model.draw(&(0..4).map(|i| (c[i], c[(i + 1) % 4])).collect::<Vec<_>>(), false);
        d.bring(brick);
        let f = d.model.faces().next().unwrap().0;
        d.model.paint_side(f, false, p.front);
        d.model.paint_side(f, true, p.back);
        let dir = Dir::new("sides");
        let all = [export::dae::write(&d.tree(), "s"), export::obj::write(&d.tree(), "s")];
        all.iter().flat_map(|f| &f.beside).for_each(|(n, b)| _ = dir.put(n, b));
        let beside = Beside::new(&dir.0.join("s.obj"));
        for (kind, b) in all_formats(&d).into_iter().take(3) {
            let (back, _) = load(kind, &b, &beside).unwrap();
            let t = back.tree();
            let f: Vec<_> = t.nodes.iter().flat_map(|n| n.faces()).collect();
            assert_eq!(f.len(), 1, "{kind:?}");
            let (f, c) = (f[0].1, f[0].2);
            let c = if f.n.z > 0.0 { c } else { c.turned() };
            let rgb = |p: Option<Paint>| p.map(|p| if let Paint::Plain(c) = p { c } else { back.materials.get(p.id().unwrap()).unwrap().color });
            let want = |p: Option<Paint>| p.map(|p| if let Paint::Plain(c) = p { c } else { d.materials.get(1).unwrap().color });
            assert_eq!((rgb(c.front), rgb(c.back)), (want(p.front), want(p.back)), "{kind:?}");
            if let Some(q) = c.back.filter(|_| p.back == Some(brick)) {
                let (a, b) = (q.uv().unwrap(), brick.uv().unwrap());
                let off = a.at(DVec3::ZERO) - b.at(DVec3::ZERO);
                let q = DVec3::new(0.3, 0.4, 0.);
                let (a, b) = (a.at(q) - off, b.at(q));
                assert!(a.distance(b) < 1e-5, "{kind:?} {a} {b}");
            }
        }
    }
}
