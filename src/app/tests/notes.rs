//! Guides, dimensions and texts, and what they hold on to.

use super::*;
use crate::doc::Doc;
use crate::note::{Note, What};
use crate::render::Item;

fn lines(app: &App) -> Vec<(DVec3, DVec3)> {
    let of = |n: &Note| if let What::Line { p, d } = n.what { Some((p, d)) } else { None };
    app.doc.notes.iter().filter_map(of).collect()
}
fn points(app: &App) -> Vec<DVec3> {
    let of = |n: &Note| if let What::Point { p, .. } = n.what { Some(p) } else { None };
    app.doc.notes.iter().filter_map(of).collect()
}
/// Distance of a point from a guide line, in the coordinates of both.
fn off(p: DVec3, (q, d): (DVec3, DVec3)) -> f64 {
    (p - q).cross(d).length()
}

#[test]
fn a_parallel_guide_from_an_edge() {
    let mut app = cube();
    app.keys_typed("t");
    app.click(dvec3(1.2, 0., 2.));
    app.hover(dvec3(1.2, 0.7, 2.));
    app.measure("0.5", dvec3(1.2, 0.7, 2.));
    let l = lines(&app);
    assert_eq!(l.len(), 1);
    near(l[0].1.x.abs(), 1.0);
    near(off(dvec3(0., 0.5, 2.), l[0]), 0.0);
    // Another value replaces it.
    app.measure("0.8", dvec3(1.2, 0.7, 2.));
    let l = lines(&app);
    assert_eq!(l.len(), 1);
    near(off(dvec3(0., 0.8, 2.), l[0]), 0.0);
    // Drawing snaps to it, and to where it crosses an edge.
    app.keys_typed("l");
    let s = app.at(dvec3(0.63, 0.8, 2.)).snap;
    near(off(s.p, l[0]), 0.0);
    assert_eq!(s.via.owner, Some(Item::Note(0)));
    let s = app.at(dvec3(0., 0.8, 2.)).snap;
    near(s.p.distance(dvec3(0., 0.8, 2.)), 0.0);
    // It has no extent.
    sized(&app, 2., 2., 2.);
    assert!(app.bounds().unwrap().1.x < 2.1);
    app.step(true);
    assert!(app.doc.notes.is_empty());
    near(app.world_volume(), 8.0);
}

#[test]
fn an_edge_gives_guides_also_when_in_line_with_its_end() {
    let mut app = cube();
    app.keys_typed("t");
    // Hovering the corner first brings the extension of the edge into play.
    app.hover(dvec3(2., 0., 2.));
    app.hover(dvec3(1.5, 0., 2.));
    app.click(dvec3(1.2, 0., 2.));
    app.click(dvec3(1.3, 0.7, 2.));
    assert_eq!(lines(&app).len(), 1);
    // The axes give guides as well.
    app.click(dvec3(-1.3, 0., 0.));
    app.click(dvec3(-1.3, -0.6, 0.));
    assert_eq!(lines(&app).len(), 2);
    near(lines(&app)[1].1.x.abs(), 1.0);
}

#[test]
fn guides_in_a_skewed_group_are_square_in_the_world() {
    let mut app = skewed();
    app.open_group(0);
    app.keys_typed("t");
    let (a, b) = (dvec3(0., 0., 2.), dvec3(2., 0., 2.));
    app.click(a.lerp(b, 0.6));
    app.hover(dvec3(1.2, 0.9, 2.));
    app.measure("0.4", dvec3(1.2, 0.9, 2.));
    let l = lines(&app)[0];
    let f = app.frame();
    let (p, d) = (f.world(l.0), f.vector(l.1).normalize());
    near((f.world(a) - p).cross(d).length(), 0.4);
    near((f.world(b) - p).cross(d).length(), 0.4);
    // Closing the group keeps it there, and it can still be snapped to.
    app.exit_group();
    app.keys_typed("l");
    let e = app.at(p + d * 0.3);
    near((e.snap.p - p).cross(d).length(), 0.0);
    app.step(true);
    assert!(!app.doc.has_guides());
}

#[test]
fn guide_points_and_measuring() {
    let mut app = cube();
    app.keys_typed("t");
    // From corner to corner nothing is left behind.
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 0., 2.));
    assert!(app.doc.notes.is_empty());
    // To nowhere in particular, a point.
    app.click(dvec3(0., 0., 2.));
    app.hover(dvec3(0.7, 0., 2.));
    app.measure("0.25", dvec3(0.7, 0., 2.));
    near(points(&app)[0].distance(dvec3(0.25, 0., 2.)), 0.0);
    // It can be snapped to, moved, and erased.
    app.keys_typed("l");
    let s = app.at(dvec3(0.25, 0., 2.)).snap;
    assert_eq!(s.via.owner, Some(Item::Note(0)));
    app.sel = HashSet::from([Item::Note(0)]);
    app.keys_typed("m");
    app.click(dvec3(0., 0., 2.));
    app.measure("[1,1,2]", dvec3(1., 1., 2.));
    near(points(&app)[0].distance(dvec3(1.25, 1., 2.)), 0.0);
    sized(&app, 2., 2., 2.);
    app.delete();
    assert!(app.doc.notes.is_empty());
    app.step(true);
    assert_eq!(points(&app).len(), 1);
    app.keys_typed("e");
    app.click(dvec3(1.25, 1., 2.));
    near(app.world_volume(), 8.0);
}

#[test]
fn resizing_to_a_measured_length() {
    let mut app = cube();
    app.keys_typed("t");
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 0., 2.));
    app.measure("3", dvec3(2., 0., 2.));
    near(app.rescale.unwrap(), 1.5);
    sized(&app, 2., 2., 2.);
    app.resize_all(1.5);
    sized(&app, 3., 3., 3.);
    near(app.world_volume(), 27.0);
    app.step(true);
    near(app.world_volume(), 8.0);
    // Only the group that is open, whatever it has been through.
    let mut app = skewed();
    let other = app.world_volume();
    app.edit_doc(|d| d.copy_insts(&HashSet::from([0]), &DAffine3::from_translation(DVec3::X * 9.0)));
    app.doc.insts[1].def = app.doc.insts[0].def;
    app.open_group(0);
    let before = app.world_volume();
    app.resize_all(2.0);
    assert!(app.world_volume() > before + other * 6.9);
    sized(&app, 4., 4., 4.);
    app.exit_group();
    // Nonsense is refused and changes nothing.
    let n = app.undo.len();
    app.resize_all(1e-12);
    assert_eq!(app.undo.len(), n);
}

#[test]
fn protractor_guides() {
    let mut app = cube();
    app.set_tool(&tools::protractor::INFO);
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 0., 2.));
    app.hover(dvec3(1., 1., 2.));
    app.measure("30", dvec3(1., 1., 2.));
    let l = lines(&app)[0];
    near(off(dvec3(0., 0., 2.), l), 0.0);
    near(l.1.x.abs(), 30f64.to_radians().cos());
    near(l.1.y.abs(), 0.5);
    near(l.1.z, 0.0);
    // Typed again it goes elsewhere, as a slope here.
    app.measure("1:1", dvec3(1., 1., 2.));
    assert_eq!(lines(&app).len(), 1);
    near(lines(&app)[0].1.x.abs(), 0.5f64.sqrt());
}

#[test]
fn guides_can_be_hidden_and_deleted() {
    let mut app = cube();
    let guide = || Note::new(What::line(dvec3(0., 0.5, 2.), DVec3::X).unwrap());
    app.put_note(guide());
    app.put_note(guide());
    assert_eq!(app.scene.guides.len(), 0);
    app.rebuild();
    assert_eq!(app.scene.guides.len(), 2);
    app.select_all();
    assert!(app.sel.contains(&Item::Note(1)));
    (crate::app::notes::GUIDES.run)(&mut app, &Context::default());
    app.rebuild();
    assert!(app.scene.guides.is_empty() && !app.sel.contains(&Item::Note(1)));
    // A new one shows them again.
    app.put_note(guide());
    app.rebuild();
    assert_eq!(app.scene.guides.len(), 3);
    (crate::app::notes::DELETE_GUIDES.run)(&mut app, &Context::default());
    assert!(!app.doc.has_guides());
    near(app.world_volume(), 8.0);
    app.step(true);
    assert_eq!(app.doc.notes.len(), 3);
}

#[test]
fn guides_are_picked_like_edges() {
    let mut app = cube();
    app.put_note(Note::new(What::line(dvec3(0., 0.5, 2.), DVec3::X).unwrap()));
    app.keys_typed(" ");
    for x in [0.7, -0.8] {
        app.click(dvec3(x, 0.5, 2.));
        assert_eq!(app.sel, HashSet::from([Item::Note(0)]));
        app.select_none();
    }
    // Behind the box it cannot be reached.
    app.doc.notes[0].what = What::line(dvec3(0., 1.5, 1.), DVec3::X).unwrap();
    app.touch();
    app.rebuild();
    assert!(!matches!(app.item_at(app.project(dvec3(1., 1.5, 1.)).unwrap()), Some(Item::Note(_))));
    app.keys_typed("e");
    app.click(dvec3(-0.8, 1.5, 1.));
    assert!(app.doc.notes.is_empty());
    near(app.world_volume(), 8.0);
}

#[test]
fn guides_are_copied_grouped_and_saved() {
    let mut app = cube();
    app.put_note(Note::new(What::line(dvec3(0., 0.5, 2.), DVec3::X).unwrap()));
    app.put_note(Note::new(What::Point { p: dvec3(3., 0., 0.), from: None }));
    app.select_all();
    app.make_group(false);
    assert!(app.doc.notes.is_empty() && app.doc.has_guides());
    app.rebuild();
    assert!(app.scene.guides.is_empty());
    assert_eq!(app.rest.guides.len(), 1);
    assert_eq!(app.rest.guides[0].0, Item::Inst(0));
    let text = app.doc.to_json().unwrap();
    let back = crate::doc::Doc::from_json(&text).unwrap();
    assert!(back.has_guides());
    app.select_all();
    app.explode();
    assert_eq!(app.doc.notes.len(), 2);
    near(points(&app)[0].distance(dvec3(3., 0., 0.)), 0.0);
}

// ---- dimensions and texts -------------------------------------------------------------

fn texts(app: &mut App) -> Vec<(String, bool)> {
    app.touch();
    app.rebuild();
    let all = [app.scene.clone(), app.rest.clone()];
    all.iter().flat_map(|s| s.signs.iter().map(|s| (app.sign_text(s), s.note.lost())).collect::<Vec<_>>()).collect()
}
fn says(app: &mut App, want: &[&str]) {
    let got = texts(app);
    assert_eq!(got.iter().map(|t| &t.0[..]).collect::<Vec<_>>(), want);
    assert!(got.iter().all(|t| !t.1), "nothing is lost");
}
/// The box with a dimension along its top edge on the left.
fn measured() -> App {
    let mut app = cube();
    app.unit.comma = false;
    app.set_tool(&tools::dimension::INFO);
    app.click(dvec3(0., 1.3, 2.));
    app.hover(dvec3(-0.6, 1., 2.));
    app.click(dvec3(-0.6, 1., 2.));
    assert_eq!(app.doc.notes.len(), 1);
    app
}

#[test]
fn a_dimension_follows_its_edge() {
    let mut app = measured();
    says(&mut app, &["2.000 m"]);
    let What::Linear { off, along, .. } = &app.doc.notes[0].what else { panic!() };
    assert!(along.is_none() && off.y.abs() < 1e-9 && off.length() > 0.3, "{off}");
    // Pushing the side that the edge ends at.
    app.keys_typed("p");
    app.click(dvec3(0.9, 0., 1.2));
    app.measure("1.5", dvec3(0.9, 0., 1.2));
    says(&mut app, &["3.500 m"]);
    app.step(true);
    says(&mut app, &["2.000 m"]);
    // Moving everything takes it along, and resizing changes it.
    app.select_all();
    app.keys_typed("m");
    app.click(dvec3(0., 0., 2.));
    app.measure("[5,5,2]", dvec3(1., 1., 2.));
    let p = app.doc.place(0, app.doc.notes[0].anchors()[0]);
    near(p.z, 2.0);
    near(p.x, 5.0);
    app.resize_all(0.5);
    says(&mut app, &["1.000 m"]);
}

#[test]
fn a_dimension_survives_grouping_and_saving() {
    let mut app = measured();
    // The box goes into a group and the dimension stays outside.
    app.select_all();
    app.sel.retain(|i| !matches!(i, Item::Note(_)));
    app.make_group(false);
    says(&mut app, &["2.000 m"]);
    let xf = DAffine3::from_scale_rotation_translation(dvec3(1., 1.5, 1.), DQuat::from_rotation_z(0.2), dvec3(1., 2., 3.));
    app.edit_doc(|d| d.transform_insts(&HashSet::from([0]), &xf));
    says(&mut app, &["3.000 m"]);
    // Also while it is changed from inside, and when that is saved.
    app.fit();
    app.open_group(0);
    app.keys_typed("p");
    app.click(dvec3(0.9, 0., 1.2));
    app.measure("1.5", dvec3(0.9, 0., 1.2));
    says(&mut app, &["4.500 m"]);
    app.exit_group();
    let mut back = App::headless();
    back.unit.comma = false;
    back.doc = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    says(&mut back, &["4.500 m"]);
    back.edit_doc(|d| d.transform_insts(&HashSet::from([0]), &DAffine3::from_scale(DVec3::splat(2.0))));
    says(&mut back, &["9.000 m"]);
    // Dissolving the group leaves it on the same corners.
    back.select_all();
    back.explode();
    says(&mut back, &["9.000 m"]);
    back.resize_all(0.5);
    says(&mut back, &["4.500 m"]);
}

#[test]
fn a_dimension_that_lost_its_edge_says_so() {
    let mut app = measured();
    let n = app.undo.len();
    app.select_all();
    app.sel.retain(|i| !matches!(i, Item::Note(_)));
    app.delete();
    assert_eq!(texts(&mut app), [("2.000 m".to_owned(), true)]);
    app.step(true);
    assert_eq!(app.undo.len(), n);
    says(&mut app, &["2.000 m"]);
}

#[test]
fn a_dimension_is_put_elsewhere() {
    let mut app = measured();
    // Started on the corner that the first one begins at, this is a new one.
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 0., 2.));
    app.click(dvec3(1., -0.7, 2.));
    says(&mut app, &["2.000 m", "2.000 m"]);
    let What::Linear { off: was, .. } = app.doc.notes[0].what else { panic!() };
    let [a, b] = app.doc.notes[0].span().unwrap();
    app.click(a.lerp(b, 0.3));
    let n = app.undo.len();
    app.click(a.lerp(b, 0.3) - DVec3::Z * 0.6);
    let What::Linear { off, .. } = app.doc.notes[0].what else { panic!() };
    assert!(off.z < was.z - 0.5, "{was} {off}");
    assert_eq!((app.doc.notes.len(), app.undo.len()), (2, n + 1));
}

#[test]
fn dimensions_along_axes_and_moved_by_hand() {
    let mut app = cube();
    app.unit.comma = false;
    app.set_tool(&tools::dimension::INFO);
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 2., 2.));
    app.hover(dvec3(1., -0.8, 2.));
    app.lock = Some(0);
    app.click(dvec3(1., -0.8, 2.));
    says(&mut app, &["2.000 m"]);
    // Without a lock the side decides: between the points in X means X, far off both the line itself.
    app.click(dvec3(0., 0., 2.));
    app.click(dvec3(2., 2., 2.));
    app.click(dvec3(3.2, 3.4, 2.));
    assert!(texts(&mut app)[1].0.starts_with("2.828"));
    // With the move tool only the place of the text changes.
    app.sel = HashSet::from([Item::Note(0)]);
    app.keys_typed("m");
    let before = app.doc.notes[0].clone();
    app.click(dvec3(0., 0., 2.));
    app.measure("[0,-1,2]", dvec3(0., -0.5, 2.));
    let (What::Linear { off: a, .. }, What::Linear { off: b, .. }) = (&before.what, &app.doc.notes[0].what) else { panic!() };
    near((*b - *a).distance(-DVec3::Y), 0.0);
    sized(&app, 2., 2., 2.);
}

#[test]
fn radius_and_diameter() {
    let mut app = App::headless();
    app.unit.comma = false;
    app.keys_typed("c");
    app.click(DVec3::ZERO);
    app.measure("1.5", dvec3(1., 0., 0.));
    for group in [false, true] {
        if group {
            app.select_all();
            app.sel.retain(|i| !matches!(i, Item::Note(_)));
            app.make_group(false);
        }
        app.set_tool(&tools::dimension::INFO);
        let edge = app.scene.own_edges.iter().chain([]).map(|e| (e.1 + e.2) * 0.5).next();
        let edge = edge.or_else(|| app.rest.edges.first().map(|e| (e.1 + e.2) * 0.5)).unwrap();
        // Off the middle, which would be a point.
        let on = edge + (app.rest.edges.first().map(|e| e.2).or(app.scene.own_edges.first().map(|e| e.2)).unwrap() - edge) * 0.4;
        app.click(on);
        app.click(on * 1.4);
    }
    says(&mut app, &["Ø 3.000 m", "Ø 3.000 m"]);
    app.sel = HashSet::from([Item::Note(0)]);
    (crate::app::notes::ROUND_KIND.run)(&mut app, &Context::default());
    says(&mut app, &["R 1.500 m", "Ø 3.000 m"]);
    app.edit_doc(|d| d.transform_insts(&HashSet::from([0]), &DAffine3::from_scale(DVec3::splat(2.0))));
    says(&mut app, &["R 3.000 m", "Ø 6.000 m"]);
}

#[test]
fn labels_say_what_they_point_at() {
    let mut app = cube();
    app.unit.comma = false;
    app.set_tool(&tools::text::INFO);
    app.click(dvec3(0.7, 1.2, 2.));
    app.click(dvec3(1.5, 3., 2.));
    says(&mut app, &["4.00 m²"]);
    assert!(app.writing_note().is_some());
    app.leave_writing();
    app.clicks(dvec3(1.3, 0., 2.), 1);
    app.clicks(dvec3(1.3, 0., 2.), 2);
    app.leave_writing();
    says(&mut app, &["4.00 m²", "2.000 m"]);
    assert!(matches!(app.doc.notes[1].what, What::Label { leader: false, .. }));
    // Its own text can hold the measurement of a dimension.
    let mut app = measured();
    app.edit_doc(|d| d.notes[0].set_text("en az <>".into()));
    says(&mut app, &["en az 2.000 m"]);
    app.sel = HashSet::from([Item::Note(0)]);
    (crate::app::notes::MEASURED.run)(&mut app, &Context::default());
    says(&mut app, &["2.000 m"]);
}

#[test]
fn what_is_cut_away_is_not_measured() {
    let mut app = measured();
    app.rebuild();
    assert_eq!(app.scene.signs.len(), 1);
    app.place_section(dvec3(0., 0., 1.), DVec3::Z);
    app.naming = None;
    app.rebuild();
    assert!(app.scene.signs.is_empty(), "both ends are gone");
    assert!(!app.doc.notes[0].lost(), "but it still knows them");
    let corner = app.project(dvec3(0., 0., 2.)).unwrap();
    assert!(!app.pointer(corner, Modifiers::NONE).snap.kind.point(), "nor is the corner snapped to");
    app.select_none();
    app.toggle_cut(0);
    app.rebuild();
    assert_eq!(app.scene.signs.len(), 1);

    // The same with a plane inside the group that is measured from outside.
    app.step(true);
    app.step(true);
    let faces: HashSet<u32> = app.doc.model.faces().map(|f| f.0).collect();
    app.sel = faces.into_iter().map(Item::Face).chain(app.doc.model.edges().map(|e| Item::Edge(e.0))).collect();
    app.make_group(false);
    app.rebuild();
    assert_eq!(app.scene.signs.len(), 1);
    app.open_group(0);
    app.place_section(dvec3(0., 0., 1.), DVec3::Z);
    app.naming = None;
    app.exit_group();
    app.rebuild();
    assert!(app.scene.signs.is_empty() && app.rest.signs.is_empty());
}
