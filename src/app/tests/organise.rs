//! Tags, locks, the tree of groups, and what scenes remember of them.

use super::*;
use crate::app::organise::Naming;
use crate::doc::{Doc, Refusal, SolidOp};
use crate::page::Page;
use crate::render::Item;

/// The 2 m box and another group 1 m to the right of it, 1 m wide and high.
fn two_groups() -> App {
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    app.keys_typed("r");
    app.click(dvec3(3., 0., 0.));
    app.measure("1;1", dvec3(3.5, 0.5, 0.));
    app.keys_typed("p");
    app.click(dvec3(3.6, 0.4, 0.));
    app.measure("1", dvec3(3.6, 0.4, 0.));
    app.select_all();
    app.sel.remove(&Item::Inst(0));
    app.make_group(false);
    assert_eq!(app.doc.insts.len(), 2);
    near(app.world_volume(), 9.0);
    app.fit();
    app
}
fn only(app: &mut App, i: u32) {
    app.sel = HashSet::from([Item::Inst(i)]);
}
fn corners(app: &App) -> Vec<[i64; 3]> {
    let all = app.doc.flat().into_iter().flat_map(|(m, xf)| m.verts().map(move |v| xf.transform_point3(v.1)).collect::<Vec<_>>());
    let mut v: Vec<_> = all.map(|p| (p * 1e6).round().to_array().map(|x| x as i64)).collect();
    v.sort();
    v
}

#[test]
fn a_hidden_tag_takes_things_out_of_everything() {
    let mut app = two_groups();
    only(&mut app, 1);
    app.tag_anew();
    let id = app.doc.tags.list[0].id;
    assert_eq!(app.tag_selected(), Some(Some(id)));
    let on_top = dvec3(3.5, 0.5, 1.);
    let corner = app.project(dvec3(4., 0., 1.)).unwrap();
    assert!(app.item_at(app.project(on_top).unwrap()).is_some());
    near(app.pointer(corner, Modifiers::NONE).snap.p.distance(dvec3(4., 0., 1.)), 0.0);
    near(app.bounds().unwrap().1.x, 4.0);

    app.edit_tags(|t| t.tag_mut(id, |t| t.visible = false));
    app.rebuild();
    assert!(app.sel.is_empty());
    assert!(app.item_at(app.project(on_top).unwrap()).is_none());
    assert!(app.pointer(corner, Modifiers::NONE).snap.p.distance(dvec3(4., 0., 1.)) > 1e-3);
    near(app.bounds().unwrap().1.x, 2.0);
    app.select_all();
    assert_eq!(app.sel, HashSet::from([Item::Inst(0)]));
    app.step(true);
    app.rebuild();
    near(app.bounds().unwrap().1.x, 4.0);
}

#[test]
fn tags_on_loose_geometry() {
    let mut app = cube();
    let face = app.surface_at(app.project(dvec3(0.7, 1.2, 2.)).unwrap()).unwrap();
    app.sel = HashSet::from([face]);
    app.tag_anew();
    app.edit_tags(|t| t.list[0].visible = false);
    app.rebuild();
    // The rim of the face is not tagged and stays, what is below comes into reach.
    assert_ne!(app.surface_at(app.project(dvec3(0.7, 1.2, 2.)).unwrap()), Some(face));
    near(app.bounds().unwrap().1.z, 2.0);
    let all: HashSet<u32> = app.doc.model.edges().map(|e| e.0).collect();
    let faces: HashSet<u32> = app.doc.model.faces().map(|f| f.0).collect();
    app.doc.model.set_tag(&faces, &all, 1);
    app.touch();
    app.rebuild();
    assert!(app.bounds().is_none());
    // Deleting the tag brings everything back.
    app.remove_tag(1);
    app.rebuild();
    sized(&app, 2., 2., 2.);
    assert!(app.bounds().is_some() && app.doc.used_tags().is_empty());
}

#[test]
fn colours_of_tags() {
    let mut app = two_groups();
    only(&mut app, 1);
    app.tag_anew();
    app.colour_tag(1, [10, 20, 30]);
    app.show_by_tag(true);
    app.rebuild();
    assert_eq!(app.tag_colors().unwrap()[&1], [10, 20, 30]);
    app.show_by_tag(false);
    assert!(app.tag_colors().is_none());
}

#[test]
fn locked_groups_stay_as_they_are() {
    let mut app = two_groups();
    only(&mut app, 1);
    app.lock_selected(true);
    let (doc, steps) = (corners(&app), app.undo.len());
    app.delete();
    only(&mut app, 1);
    app.explode();
    app.open_group(1);
    assert_eq!((app.undo.len(), app.doc.depth()), (steps, 0));
    assert!(!app.note.is_empty());
    // Moving everything moves only the other one.
    app.select_all();
    app.keys_typed("m");
    app.click(dvec3(0., 0., 2.));
    app.measure("[0,0,3]", dvec3(0., 0.5, 2.5));
    near(app.doc.insts[1].xf.translation.z, 0.0);
    near(app.doc.insts[0].xf.translation.z, 1.0);
    app.step(true);
    assert_eq!(corners(&app), doc);
    // The eraser and the paint tool leave it alone.
    app.keys_typed("e");
    app.click(dvec3(3.5, 0., 1.));
    assert_eq!(app.doc.insts.len(), 2);
    app.color = Some([1, 2, 3].into());
    app.keys_typed("b");
    app.click(dvec3(3.5, 0.5, 1.));
    assert_eq!(app.doc.insts[1].color, None);
    only(&mut app, 1);
    app.lock_selected(false);
    app.delete();
    assert_eq!(app.doc.insts.len(), 1);
}

#[test]
fn dragging_in_the_tree_moves_nothing_in_the_world() {
    let mut app = skewed();
    app.keys_typed("r");
    app.select_none();
    app.edit_doc(|d| {
        crate::doc::tests::add_box(d, 7.0);
        let all = d.model.faces().map(|f| f.0).collect();
        let edges = d.model.edges().map(|e| e.0).collect();
        d.make_group(&all, &edges, &HashSet::new(), false, "Grup").unwrap();
    });
    assert_eq!(app.doc.insts.len(), 2);
    // Turned only: a box does not keep its shape inside a skewed group otherwise.
    app.doc.insts[0].xf = DAffine3::from_rotation_z(0.6);
    let (was, n) = (corners(&app), app.undo.len());
    app.move_into(&[1], &[0]);
    assert_eq!((app.doc.path(), app.doc.insts.len(), app.undo.len()), (&[0][..], 1, n + 1));
    assert_eq!(corners(&app), was);
    assert_eq!(app.sole_inst(), Some(0));
    // Not into itself or what it holds.
    app.move_into(&[0], &[0, 0]);
    assert_eq!((app.undo.len(), app.note.is_empty()), (n + 1, false));
    // And out again.
    app.move_into(&[0, 0], &[]);
    assert_eq!((app.doc.depth(), app.doc.insts.len()), (0, 2));
    assert_eq!(corners(&app), was);
    // A group left empty goes, and numbers after it change.
    app.doc.enter(0);
    app.reframe();
    app.select_all();
    app.make_group(false);
    app.exit_group();
    app.move_into(&[0, 0], &[1]);
    assert_eq!(app.doc.path(), [0]);
    assert_eq!(corners(&app), was);
    app.exit_group();
    assert_eq!(app.doc.insts.len(), 1);
}

#[test]
fn the_tree_reaches_into_groups() {
    let mut app = two_groups();
    app.select_all();
    app.make_group(false);
    // A copy of the outer one shares everything until one of them is changed.
    only(&mut app, 0);
    let xf = DAffine3::from_translation(DVec3::Y * 9.0);
    app.edit_doc(|d| d.copy_insts(&HashSet::from([0]), &xf));
    app.hide_at(&[1, 0], true);
    assert!(app.doc.inst_at(&[1, 0]).unwrap().hidden > 0);
    assert_eq!(app.doc.inst_at(&[0, 0]).unwrap().hidden, 0);
    assert_eq!(app.doc.depth(), 0);
    app.rename(&Naming::Inst(vec![0, 1]), "Kapı".into());
    assert_eq!(app.doc.name(app.doc.inst_at(&[0, 1]).unwrap().def), "Kapı");
    assert_ne!(app.doc.name(app.doc.inst_at(&[1, 1]).unwrap().def), "Kapı");
    app.select_at(&[1, 1], Modifiers::NONE);
    assert_eq!((app.doc.path(), app.sole_inst()), (&[1][..], Some(1)));
    app.lock_at(&[0], true);
    app.select_at(&[0, 1], Modifiers::NONE);
    assert_eq!(app.doc.path(), [1]);
    assert!(app.doc.reparent(&[1, 0], &[0]).is_none());
    near(app.world_volume(), 18.0);
}

#[test]
fn scenes_bring_back_what_was_to_be_seen() {
    let mut app = two_groups();
    only(&mut app, 1);
    app.tag_anew();
    app.add_page();
    app.hide(&HashSet::from([Item::Inst(0)]));
    app.edit_tags(|t| t.list[0].visible = false);
    app.add_page();
    app.go_page(0);
    assert!(app.doc.tags.shows(1) && app.doc.insts[0].hidden == 0);
    let n = app.undo.len();
    app.go_page(1);
    assert!(!app.doc.tags.shows(1) && app.doc.insts[0].hidden > 0);
    assert_eq!(app.undo.len(), n);
    // Also from a file, and after the groups have changed places.
    app.doc.insts.swap(0, 1);
    let mut back = App::headless();
    back.doc = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    back.touch();
    back.go_page(0);
    assert!(back.doc.insts.iter().all(|i| i.hidden == 0));
    back.go_page(1);
    assert!(back.doc.insts[1].hidden > 0 && back.doc.insts[0].hidden == 0 && !back.doc.tags.shows(1));
    // Scenes of older files say nothing about it.
    let old = Page { off: None, hidden: None, ..back.doc.pages[0].clone() };
    back.doc.pages = Arc::new(vec![old]);
    back.go_page(0);
    assert!(back.doc.insts[1].hidden > 0 && !back.doc.tags.shows(1));
}

#[test]
fn tags_travel_with_the_clipboard() {
    let mut app = two_groups();
    only(&mut app, 1);
    app.tag_anew();
    app.rename(&Naming::Tag(1), "Kapılar".into());
    let clip = app.doc.copy(&HashSet::new(), &HashSet::new(), &HashSet::from([1]));
    let mut other = Doc::default();
    Arc::make_mut(&mut other.tags).add("Duvar");
    other.paste(&clip, &DAffine3::IDENTITY);
    assert_eq!(other.tags.list.iter().map(|t| &t.name[..]).collect::<Vec<_>>(), ["Duvar", "Kapılar"]);
    assert_eq!(other.insts[0].tag, 2);
}

#[test]
fn steps_of_length_and_angle() {
    use crate::units::{Format, Unit, Units};
    let mut app = cube();
    app.unit = Units { snap_length: true, length_step: 0.25, angle_step: 10.0, ..app.unit };
    app.keys_typed("l");
    app.click(DVec3::ZERO);
    let s = app.at(dvec3(-0.61, 0., 0.)).snap;
    near(s.p.x, -0.5);
    // What is there comes first: the corner is not at a multiple of 0.75.
    app.unit.length_step = 0.75;
    near(app.at(dvec3(2., 0., 0.)).snap.p.x, 2.0);
    app.cancel();
    app.keys_typed("p");
    app.click(dvec3(0.9, 1.2, 2.));
    app.hover(dvec3(0.9, 1.2, 2.66));
    app.click(dvec3(0.9, 1.2, 2.66));
    sized(&app, 2., 2., 2.75);
    app.keys_typed("r");
    app.click(dvec3(-1., -1., 0.));
    app.click(dvec3(-2.6, -3.1, 0.));
    let low = app.doc.model.bounds().unwrap().0;
    near(low.distance(dvec3(-2.5, -3.25, 0.)), 0.0);
    // Units belong to the document.
    app.set_units(Units { format: Format::Architectural, ..app.unit }.settle());
    assert_eq!(app.unit.fmt(0.3048 * 2.5), "2' 6\"");
    app.doc.units = Some(app.unit);
    let back = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    assert_eq!(back.units.map(|u| u.format), Some(Format::Architectural));
    assert_eq!(Units::of(Unit::Mm).settle().fmt(1.5), "1500 mm");
}

#[test]
fn drawing_follows_moved_axes() {
    let mut app = cube();
    app.fit();
    let (was, volume) = (corners(&app), app.world_volume());
    let n = app.undo.len();
    app.set_tool(&tools::axes::INFO);
    // Origin at a corner, red along the box's +Y, green towards -X.
    app.click(dvec3(2., 0., 2.));
    app.click(dvec3(2., 2., 2.));
    app.click(dvec3(0., 0., 2.));
    assert_eq!(app.undo.len(), n + 1);
    near(app.doc.root().translation.distance(dvec3(2., 0., 2.)), 0.0);
    near(app.doc.root().matrix3.x_axis.distance(DVec3::Y), 0.0);
    near(app.doc.root().matrix3.y_axis.distance(DVec3::NEG_X), 0.0);
    assert_eq!(corners(&app), was);
    near(app.world_volume(), volume);

    // Typed coordinates and planes are those of the new axes.
    app.keys_typed("l");
    app.click(dvec3(0., 0., 0.));
    app.measure("[1;1;0]", dvec3(1., 0.5, 0.));
    assert!(app.doc.model.verts().any(|v| v.1 == dvec3(1., 1., 0.)));
    assert!(corners(&app).contains(&[1_000_000, 1_000_000, 2_000_000]));
    app.step(true);

    let mut read = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    near(read.root().translation.distance(dvec3(2., 0., 2.)), 0.0);
    std::mem::swap(&mut read, &mut app.doc);
    assert_eq!(corners(&app), was);
    std::mem::swap(&mut read, &mut app.doc);

    app.step(true);
    assert_eq!(app.doc.root(), DAffine3::IDENTITY);
    assert_eq!(corners(&app), was);
    app.step(false);
    assert!((tools::axes::RESET.enabled)(&app));
    let ctx = eframe::egui::Context::default();
    (tools::axes::RESET.run)(&mut app, &ctx);
    near(app.doc.root().translation.length(), 0.0);
    assert_eq!(corners(&app), was);
    assert!(app.doc.model.verts().any(|v| v.1 == dvec3(2., 2., 2.)));
}

#[test]
fn axes_of_a_group_turn_alone_and_with_all_its_copies() {
    let mut app = two_groups();
    // A mirrored, unevenly scaled copy shares the definition.
    let mut copy = app.doc.insts[0].clone();
    copy.xf = DAffine3::from_scale_rotation_translation(dvec3(-1., 2., 1.), DQuat::from_rotation_z(0.3), dvec3(-4., 1., 0.));
    app.edit_doc(|d| {
        copy.key = 99;
        d.insts.push(copy);
    });
    app.fit();
    let (was, volume) = (corners(&app), app.world_volume());
    app.open_group(0);
    let face = app.doc.model.faces().find(|(_, f)| f.n.x > 0.9).unwrap().0;
    app.sel = HashSet::from([Item::Face(face)]);
    let ctx = eframe::egui::Context::default();
    (tools::axes::ALIGN.run)(&mut app, &ctx);
    assert_eq!(app.doc.root(), DAffine3::IDENTITY);
    near(app.doc.model.face(face).unwrap().n.distance(DVec3::Z), 0.0);
    assert!(app.doc.model.face(face).unwrap().loops[0].iter().all(|&v| app.doc.model.v(v).z.abs() < 1e-9));
    app.exit_group();
    assert_eq!(corners(&app), was);
    near(app.world_volume(), volume);
}

#[test]
fn fronts_are_those_of_the_axes() {
    let mut app = cube();
    app.edit_doc(|d| d.set_axes(&DAffine3::from_rotation_z(0.5)));
    app.axis_view(std::f64::consts::FRAC_PI_2, 0.0);
    near(app.camera.forward().distance(DAffine3::from_rotation_z(0.5).transform_vector3(DVec3::Y)), 0.0);
}

#[test]
fn axes_tool_leaves_nothing_behind() {
    let mut app = cube();
    app.fit();
    let n = app.undo.len();
    app.set_tool(&tools::axes::INFO);
    app.click(dvec3(2., 0., 2.));
    // No direction at all, and then one along the red axis itself.
    app.click(dvec3(2., 0., 2.));
    app.click(dvec3(2., 2., 2.));
    app.click(dvec3(2., 1., 2.));
    app.cancel();
    assert_eq!((app.undo.len(), app.doc.root()), (n, DAffine3::IDENTITY));
}

#[test]
fn letters_stand_on_what_they_are_put_on() {
    let mut app = cube();
    app.fit();
    assert!(!app.write_letters("  ", "0.5", "0.1"), "nothing to write");
    assert!(!app.write_letters("a", "0", "0.1") && !app.write_letters("a", "1", "-3") && !app.write_letters("a", "x", "1"));
    let n = app.undo.len();
    assert!(app.write_letters("Oğuz", "0.5", "0.1"));
    app.cancel();
    assert_eq!((app.undo.len(), app.doc.insts.len()), (n, 0));

    assert!(app.write_letters("Oğuz", "0.5", "0.1"));
    app.click(dvec3(0.3, 0., 0.7));
    assert_eq!((app.undo.len(), app.doc.insts.len()), (n + 1, 1));
    let (lo, hi) = app.doc.inst_bounds(0).unwrap();
    near(lo.x, 0.3);
    near(lo.y, -0.1);
    near(hi.y, 0.0);
    assert!(lo.z > 0.4 && lo.z < 0.7 && hi.z > 1.15, "upright on the wall: {lo} {hi}");
    assert_eq!(app.doc.name(app.doc.insts[0].def), "Oğuz");
    assert!(app.world_volume() > 8.0);

    // The same size in the world, and not mirrored, inside a mirrored and stretched group.
    let volume = app.world_volume() - 8.0;
    let mut app = cube();
    app.select_all();
    app.make_group(false);
    app.edit_doc(|d| d.insts[0].xf = DAffine3::from_scale_rotation_translation(dvec3(-1., 2., 1.), DQuat::from_rotation_z(0.3), DVec3::ZERO));
    app.fit();
    app.open_group(0);
    assert!(app.write_letters("Oğuz", "0.5", "0.1"));
    app.click(dvec3(0.3, 0.4, 2.));
    near(app.world_volume(), 16.0 + volume);
    let xf = app.doc.xf() * app.doc.insts[0].xf;
    near(xf.matrix3.determinant(), 1.0);
    near(xf.transform_vector3(DVec3::Z).distance(DVec3::Z), 0.0);
}

#[test]
fn section_planes_have_tags_and_follow_axes_and_scenes() {
    let mut app = two_groups();
    app.place_section(dvec3(0., 0., 1.5), DVec3::Z);
    app.naming = None;
    app.tag_anew();
    let id = app.doc.tags.list[0].id;
    assert_eq!(app.doc.sections.list[0].tag, id);
    app.rebuild();
    assert_eq!(app.scene.planes.len(), 1);
    app.add_page();

    app.edit_tags(|t| t.tag_mut(id, |t| t.visible = false));
    app.rebuild();
    assert!(app.scene.planes.is_empty() && app.sel.is_empty(), "not shown");
    assert!(app.cut_away(dvec3(1., 1., 1.9)), "and cutting all the same, like a hidden one");
    app.edit_doc(|d| d.set_cuts(&[]));

    // Other axes leave the plane where it is in the world.
    let was = app.doc.planes(true).len();
    app.edit_doc(|d| d.set_axes(&DAffine3::from_rotation_translation(DQuat::from_rotation_x(0.5), dvec3(1., 2., 3.))));
    app.edit_tags(|t| t.tag_mut(id, |t| t.visible = true));
    let planes = app.doc.planes(false);
    assert_eq!((was, planes.len()), (0, 1));
    near(planes[0].pl.n.distance(DVec3::Z), 0.0);
    near(planes[0].pl.d, 1.5);

    // The scene had it cutting.
    app.go_page(0);
    assert_eq!(app.doc.cuts(), [app.doc.sections.list[0].id]);
    app.edit_doc(|d| d.remove_tag(id));
    assert_eq!(app.doc.sections.list[0].tag, 0);
}

#[test]
fn solids_keep_the_first_tag_and_leave_locked_groups_alone() {
    let mut app = two_groups();
    app.edit_doc(|d| d.transform_insts(&HashSet::from([1]), &DAffine3::from_translation(dvec3(-1.5, 0.5, 0.5))));
    only(&mut app, 1);
    app.tag_anew();
    let id = app.doc.tags.list[0].id;
    only(&mut app, 0);
    app.lock_selected(true);
    let before = app.doc.insts.clone();
    app.delete();
    assert_eq!(app.sel, HashSet::from([Item::Inst(0)]), "still there and still selected");
    assert_eq!(app.doc.solid_op(SolidOp::Union, &[1, 0], "x"), Err((Some(0), Refusal::Locked)));
    assert_eq!(app.doc.insts, before);
    only(&mut app, 0);
    app.lock_selected(false);
    let new = app.doc.solid_op(SolidOp::Union, &[1, 0], "x").unwrap();
    assert_eq!((new.len(), app.doc.insts[new[0]].tag), (1, id));
    near(app.world_volume(), 8.5);
}

#[test]
fn new_things_get_the_current_tag() {
    let mut app = cube();
    app.edit_tags(|t| _ = t.add("Duvar"));
    app.edit_tags(|t| _ = t.add("Kapı"));
    app.draw_on(2);
    assert_eq!(app.current_tag(), 2);
    app.keys_typed("r");
    app.click(dvec3(3., 0., 0.));
    app.measure("1;1", dvec3(3.5, 0.5, 0.));
    app.keys_typed("p");
    app.click(dvec3(3.6, 0.4, 0.));
    app.measure("1", dvec3(3.6, 0.4, 0.));
    let m = &app.doc.model;
    let tagged = |t| (m.edges().filter(|e| e.1.tag == t).count(), m.faces().filter(|f| f.1.tag == t).count());
    assert_eq!((tagged(0), tagged(2)), ((12, 6), (12, 6)));
    // Typing again repeats it just so.
    assert!(app.retype("2"));
    assert_eq!(app.doc.model.faces().filter(|f| f.1.tag == 2).count(), 6);
    // Moving and painting do not count as new.
    app.select_all();
    app.make_group(false);
    assert_eq!(app.doc.insts[0].tag, 2);
    assert_eq!(app.doc.flat()[1].0.faces().filter(|f| f.1.tag == 2).count(), 6);
    // What is pasted or exploded keeps its own.
    app.draw_on(1);
    app.select_all();
    app.explode();
    assert_eq!(app.doc.model.faces().filter(|f| f.1.tag == 1).count(), 0);
    // Hidden, it is given up; chosen again, it is shown.
    app.edit_tags(|t| t.tag_mut(1, |t| t.visible = false));
    assert_eq!(app.current_tag(), 0);
    app.draw_on(1);
    assert!(app.doc.tags.shows(1) && app.current_tag() == 1);
    app.remove_tag(1);
    assert_eq!((app.current_tag(), app.doc.model.ink), (0, 0));
}

#[test]
fn names_and_colours_are_undone_as_one_step() {
    let mut app = two_groups();
    app.edit_tags(|t| _ = t.add("Duvar"));
    let (steps, colour) = (app.undo.len(), app.doc.tags.list[0].color);
    for c in 0..5 {
        app.colour_tag(1, [c, 0, 0]);
    }
    let def = app.doc.insts[0].def;
    for name in ["K", "Ka", "Kapı"] {
        app.edit_on(crate::app::history::Ongoing::Name(def), |d| d.rename(def, name.into()));
    }
    assert_eq!(app.undo.len(), steps + 2);
    app.step(true);
    assert_eq!((app.doc.name(def), app.doc.tags.list[0].color), ("Grup 1", [4, 0, 0]));
    app.step(true);
    assert_eq!(app.doc.tags.list[0].color, colour);
    app.step(false);
    app.step(false);
    assert_eq!(app.doc.name(def), "Kapı");
    // After something else it is another step.
    app.colour_tag(1, [9, 9, 9]);
    app.colour_tag(1, [8, 9, 9]);
    assert_eq!(app.undo.len(), steps + 3);
}

#[test]
fn scenes_keep_the_axes() {
    let mut app = two_groups();
    app.add_page();
    let turned = DAffine3::from_rotation_translation(glam::DQuat::from_rotation_z(0.6), dvec3(1., 2., 0.5));
    app.edit_doc(|d| d.set_axes(&turned));
    app.add_page();
    let (world, steps) = (corners(&app), app.undo.len());
    app.open_group(0);
    app.go_page(0);
    assert_eq!((app.doc.root(), app.doc.path()), (DAffine3::IDENTITY, &[0][..]));
    assert_eq!(corners(&app), world);
    app.go_page(1);
    assert!(app.doc.root().abs_diff_eq(turned, 1e-12));
    assert_eq!((corners(&app), app.undo.len()), (world, steps), "nothing moves and there is nothing to undo");
    // Through a file, where a scene without axes leaves them alone.
    let d = Doc::from_json(&app.doc.to_json().unwrap()).unwrap();
    assert!(d.pages[1].axes.unwrap().abs_diff_eq(turned, 1e-12));
    app.edit_doc(|d| std::sync::Arc::make_mut(&mut d.pages)[0].axes = None);
    app.go_page(0);
    assert!(app.doc.root().abs_diff_eq(turned, 1e-12));
}
