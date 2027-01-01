//! Files written by the parser's own writer, which are of version 2017, and two small ones
//! of other versions, see `samples`.

use super::*;
use crate::note::What;
use glam::{DVec3, dvec3};
use openskp::create::*;

const NEW: &[u8] = include_bytes!("samples/groups-2021.skp");
const ANCIENT: &[u8] = include_bytes!("samples/picture-3.skp");
const IN: f64 = 0.0254;
const SQUARE: [[f64; 3]; 4] = [[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];

fn load(data: &[u8]) -> Result<(Doc, Report), Trouble> {
    read(data.to_vec(), |_| {})
}
fn near(a: DVec3, b: DVec3) -> bool {
    a.distance(b) < 1e-6
}

#[test]
fn a_model_comes_with_everything_it_has() {
    let mut b = create();
    let glass = b.add_material("Cam", [10, 200, 30], Some(0.4)).unwrap();
    let back = b.add_material("Arka", [200, 0, 0], None).unwrap();
    let walls = b.add_layer("Duvar", &LayerOptions { hidden: true, ..Default::default() }).unwrap();
    let mut d = b.add_component_definition("Kutu", &DefinitionOptions::default()).unwrap();
    d.add_face(&SQUARE, &FaceOptions { material: Some(glass), back_material: Some(back), ..Default::default() }).unwrap();
    let h = d.close().unwrap();
    b.add_face(&[[0.0, 0.0, 5.0], [9.0, 0.0, 5.0], [9.0, 9.0, 5.0]], &FaceOptions { hidden: true, back_material: Some(back), ..Default::default() }).unwrap();
    let put = |x: f64| InstanceOptions { translation: [x, 0.0, 0.0], layer: Some(walls), ..Default::default() };
    b.add_instance(h, &put(100.0)).unwrap();
    b.add_instance(h, &InstanceOptions { hidden: true, name: Some("Sol".into()), ..put(-100.0) }).unwrap();
    b.add_construction_line([0.0, 3.0, 0.0], None, Some([1.0, 0.0, 0.0]), &GuideOptions::default()).unwrap();
    b.add_dimension([0.0; 3], [10.0, 0.0, 0.0], 4.0).unwrap();
    b.add_section_plane([0.0, 0.0, 2.0], [0.0, 0.0, -1.0]).unwrap();
    b.add_scene("Üst", [0.0, 0.0, 100.0], [0.0; 3], &SceneOptions { up: Some([0.0, 1.0, 0.0]), ..Default::default() }).unwrap();

    let (doc, r) = load(&b.to_bytes().unwrap()).unwrap();
    assert_eq!((r.version, r.faces, r.groups, r.components, r.materials, r.tags, r.scenes, r.notes, r.sections), (2017, 2, 0, 1, 2, 1, 1, 2, 1));
    assert!(r.old() && r.moved.is_none());
    assert_eq!(r.lost, [(Loss::Names, 1), (Loss::SectionStates, 1)].into());

    assert_eq!(doc.insts.len(), 2);
    let def = doc.insts[0].def;
    assert_eq!((doc.name(def), doc.is_component(def), def), ("Kutu", true, doc.insts[1].def));
    let model = doc.parts(def).0;
    let mut at: Vec<(f64, bool)> = doc.insts.iter().map(|i| (i.xf.translation.x / IN, i.hidden > 0)).collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!((at[0].0 + 100.0).abs() < 1e-6 && (at[1].0 - 100.0).abs() < 1e-6 && at[0].1 && !at[1].1);
    let (_, f) = model.faces().next().unwrap();
    assert!((crate::geom::newell(&f.loops[0].iter().map(|v| model.v(*v)).collect::<Vec<_>>()).z / 2.0 - 100.0 * IN * IN).abs() < 1e-6);
    let name = |p: Option<crate::material::Paint>| doc.materials.get(p.unwrap().id().unwrap()).unwrap().name.clone();
    assert_eq!((name(f.color.front), name(f.color.back)), ("Cam".into(), "Arka".into()));
    let (_, top) = doc.model.faces().next().unwrap();
    assert_eq!((name(top.color.back), top.color.front, top.hidden > 0), ("Arka".into(), None, true));

    assert_eq!((doc.tags.list[0].name.as_str(), doc.tags.list[0].visible), ("Duvar", false));
    assert!(doc.insts.iter().all(|i| i.tag == doc.tags.list[0].id));
    assert!(doc.notes.iter().any(|n| matches!(n.what, What::Line { p, d } if near(p, dvec3(0.0, 3.0 * IN, 0.0)) && near(d.abs(), DVec3::X))));
    assert!(doc.notes.iter().any(|n| matches!(&n.what, What::Linear { ends: [a, b], off, .. }
        if (a.p.distance(b.p) - 10.0 * IN).abs() < 1e-6 && (off.length() - 4.0 * IN).abs() < 1e-6)));
    // What is below is kept, so that the side above is cut off.
    let s = &doc.sections.list[0];
    assert!(near(s.n, DVec3::Z) && (s.p.z - 2.0 * IN).abs() < 1e-6 && doc.sections.active.is_none());
    let page = &doc.pages[0];
    assert_eq!(page.name, "Üst");
    assert!(near(page.camera.eye, dvec3(0.0, 0.0, 100.0 * IN)) && page.camera.pitch < -1.57);
}

#[test]
fn a_new_file_with_a_damaged_model_says_so() {
    let mut extra = container::Extra { torn: true, ..Default::default() };
    let m = openskp::parse_skp(NEW, &ParseOptions::new()).unwrap();
    let (_, r) = convert(&m, 21, std::mem::take(&mut extra), &|_| {}).unwrap();
    assert_eq!(r.lost.get(&Loss::Torn), Some(&1));
    assert!(!container::extra(NEW).torn && !container::extra(ANCIENT).torn);
    let (empty, torn) = (SkpModel::default(), container::Extra { torn: true, ..Default::default() });
    assert_eq!(convert(&empty, 21, torn, &|_| {}).err(), Some(Trouble::Damaged));
}

#[test]
fn groups_have_names_and_are_within_each_other() {
    let (doc, r) = load(NEW).unwrap();
    assert!(!r.old());
    assert_eq!((r.faces, r.groups, r.components, r.materials, r.tags), (4, 1, 3, 3, 2));
    let all: Vec<&crate::doc::Inst> = (0..5).flat_map(|d| doc.parts(d).1).collect();
    assert!(all.len() > doc.insts.len() && all.iter().any(|i| !doc.is_component(i.def)));
    assert!(all.iter().any(|i| i.color.is_some()));
}

#[test]
fn pictures_of_the_oldest_files_are_kept() {
    let (doc, r) = load(ANCIENT).unwrap();
    assert_eq!((r.version, r.faces, r.edges, r.materials), (3, 1, 4, 1));
    let (_, f) = doc.model.faces().next().unwrap();
    let paint = f.color.front.unwrap();
    assert!(doc.materials.get(paint.id().unwrap()).unwrap().texture.is_some());
}

/// The parser loses its place in files with such pictures, see `without_qualities`.
#[test]
fn a_preview_as_jpeg_does_not_cost_the_rest_of_the_model() {
    let mut b = create();
    let mut d = b.add_component_definition("Kutu", &DefinitionOptions::default()).unwrap();
    d.add_face(&SQUARE, &FaceOptions::default()).unwrap();
    let h = d.close().unwrap();
    b.add_instance(h, &InstanceOptions::default()).unwrap();
    let data = b.to_bytes().unwrap();
    // The preview, which is missing, and the number of things in the scene come before the first of them.
    let at = data.windows(18).position(|w| w == b"CComponentInstance").unwrap() - 12;
    assert_eq!(data[at..at + 6], [0, 0, 1, 0, 0, 0]);
    let jpeg = [&[0xff, 0xd8, 0xff, 0xe0][..], &[5; 200]].concat();
    let preview = [&[0xff, 0xff, 3, 0, 4, 0][..], b"CDib", &[1, 0, 0, 0], &(jpeg.len() as u32).to_le_bytes(), &jpeg, &[70, 0, 0, 0]].concat();
    let with = [&data[..at], &preview, &data[at + 2..]].concat();
    for file in [data, with] {
        let (doc, r) = load(&file).unwrap();
        assert_eq!((doc.insts.len(), r.faces, r.edges, r.components), (1, 1, 4, 1));
        assert!(!r.lost.contains_key(&Loss::Unread));
    }
}

#[test]
fn faces_out_of_plane_are_kept_as_triangles() {
    // The writer refuses them, so a corner is moved in the file.
    let bent = |z: f64| {
        let mut b = create();
        b.add_face(&SQUARE, &FaceOptions::default()).unwrap();
        let mut data = b.to_bytes().unwrap();
        let corner: Vec<u8> = SQUARE[2].iter().flat_map(|x| x.to_le_bytes()).collect();
        let at = data.windows(24).position(|w| w == corner).unwrap();
        data[at + 16..at + 24].copy_from_slice(&z.to_le_bytes());
        load(&data).unwrap()
    };
    let (doc, r) = bent(0.0004);
    assert_eq!((r.faces, r.edges, r.lost.get(&Loss::Bent)), (1, 4, None));
    assert_eq!(doc.model.faces().count(), 1);
    let (doc, r) = bent(0.01);
    assert_eq!((r.faces, r.edges, r.lost.get(&Loss::Bent)), (2, 5, Some(&1)));
    assert_eq!(doc.model.edges().filter(|e| e.1.soft).count(), 1);
}

#[test]
fn a_model_far_away_is_moved_to_the_origin() {
    let mut b = create();
    let far = 5.0e6;
    b.add_face(&SQUARE.map(|[x, y, z]| [x + far, y, z]), &FaceOptions::default()).unwrap();
    let (doc, r) = load(&b.to_bytes().unwrap()).unwrap();
    assert!((r.moved.unwrap() - far * IN).abs() < 2.0);
    assert!(doc.model.verts().all(|v| v.1.length() < 2.0));
}

#[test]
fn damaged_files_are_refused_or_read_but_never_more_than_that() {
    assert_eq!(load(b"").err(), Some(Trouble::Damaged));
    assert_eq!(load(b"{17.0.1}").err(), Some(Trouble::Damaged));
    let empty = openskp::create::create().to_bytes();
    assert!(empty.is_err() || load(&empty.unwrap()).err() == Some(Trouble::Empty));
    let mut state = 7u64;
    let mut below = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    };
    let mut read = 0;
    for file in [NEW, ANCIENT] {
        for k in 0..150 {
            let mut data = file.to_vec();
            if k % 3 == 0 {
                data.truncate(below(data.len()));
            } else {
                for _ in 0..=k % 5 {
                    let i = below(data.len());
                    data[i] = below(256) as u8;
                }
            }
            if let Ok((doc, _)) = load(&data) {
                read += 1;
                // Whatever it is, it can be saved and opened again.
                let text = doc.to_json().unwrap();
                assert!(Doc::from_json(&text).is_ok());
            }
        }
    }
    assert!(read > 20);
}
