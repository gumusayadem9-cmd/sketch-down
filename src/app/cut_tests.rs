//! Intersecting, solid tools and sections, driven like the viewport does.

use super::*;
use crate::doc::With;
use glam::dvec3;
use tools::solid;

/// Boxes as groups, each from its lowest corner and size.
fn blocks(at: &[(DVec3, DVec3)]) -> App {
    let mut app = App::headless();
    for &(o, s) in at {
        app.doc.model.draw(
            &[
                (o, o + DVec3::X * s.x),
                (o + DVec3::X * s.x, o + dvec3(s.x, s.y, 0.)),
                (o + dvec3(s.x, s.y, 0.), o + DVec3::Y * s.y),
                (o + DVec3::Y * s.y, o),
            ],
            false,
        );
        let (f, n) = app.doc.model.faces().map(|(i, f)| (i, f.n.z)).next().unwrap();
        app.doc.model.push_pull(f, s.z * n).unwrap();
        let faces = app.doc.model.faces().map(|f| f.0).collect();
        app.doc.make_group(&faces, &HashSet::new(), &HashSet::new(), false, "Grup").unwrap();
    }
    app.touch();
    app.fit();
    app
}
fn volumes(app: &App) -> Vec<f64> {
    (0..app.doc.insts.len()).map(|i| app.doc.inst_volume(i).map_or(-1.0, |v| (v * 1e6).round() / 1e6)).collect()
}
const TWO: [(DVec3, DVec3); 2] = [(DVec3::ZERO, dvec3(2., 2., 2.)), (dvec3(1., 1., 1.), dvec3(2., 2., 2.))];
/// Spots on the tops of `TWO`.
const LOW: DVec3 = dvec3(0.5, 0.4, 2.);
const HIGH: DVec3 = dvec3(2., 2., 3.);

#[test]
fn subtracting_by_clicks() {
    let mut app = blocks(&TWO);
    app.set_tool(&solid::SUBTRACT);
    app.click(HIGH);
    assert!(app.tool().busy());
    app.click(HIGH);
    assert_eq!(volumes(&app), [8., 8.]);
    app.click(LOW);
    assert_eq!(volumes(&app), [7.]);
    assert_eq!(app.doc.inst_bounds(0).unwrap().0, DVec3::ZERO);
    assert!(!app.tool().busy() && app.sel.len() == 1);
    app.step(true);
    assert_eq!(volumes(&app), [8., 8.]);
    // Esc forgets the first click.
    app.click(HIGH);
    app.cancel();
    app.click(LOW);
    app.click(HIGH);
    assert_eq!(app.doc.inst_bounds(0).unwrap().1, DVec3::splat(3.));
}

#[test]
fn going_on_with_more_solids() {
    let three = [TWO[0], TWO[1], (dvec3(-3., 0., 0.), dvec3(3.5, 1., 1.))];
    let mut app = blocks(&three);
    app.set_tool(&solid::UNION);
    app.click(LOW);
    app.click(HIGH);
    app.click(dvec3(-2., 0.5, 1.));
    assert_eq!(volumes(&app), [18.]);
    // The one that trims keeps its place however the numbers shift.
    for order in [[0, 1, 2], [2, 1, 0], [1, 0, 2]] {
        let mut app = blocks(&order.map(|i| three[i]));
        app.set_tool(&solid::TRIM);
        app.click(LOW);
        app.click(HIGH);
        app.click(dvec3(-2., 0.5, 1.));
        let mut v = volumes(&app);
        v.sort_by(f64::total_cmp);
        assert_eq!(v, [3., 7., 8.]);
    }
}

#[test]
fn selected_solids_are_used_at_once() {
    let mut app = blocks(&TWO);
    app.select_all();
    app.set_tool(&solid::INTERSECT);
    assert_eq!(volumes(&app), [1.]);
    app.step(true);
    app.set_tool(&tools::select::INFO);
    app.sel = HashSet::from([Item::Inst(1)]);
    app.set_tool(&solid::SPLIT);
    app.click(LOW);
    assert_eq!(volumes(&app), [1., 7., 7.]);
}

#[test]
fn what_is_not_solid_is_refused() {
    let mut app = blocks(&TWO);
    app.open_group(0);
    let f = app.doc.model.faces().next().unwrap().0;
    app.edit(|m| m.erase_faces([f]));
    app.exit_group();
    let steps = app.undo.len();
    app.set_tool(&solid::UNION);
    app.click(LOW);
    assert!(!app.tool().busy() && app.note.contains('4'), "{}", app.note);
    app.click(HIGH);
    app.click(LOW);
    assert_eq!((app.undo.len(), app.doc.insts.len()), (steps, 2));
}

#[test]
fn intersecting_from_the_menu() {
    let mut app = blocks(&TWO);
    app.select_all();
    app.intersect(With::Selection);
    assert_eq!((app.undo.len(), app.doc.model.edges().count()), (1, 6));
    app.intersect(With::Selection);
    assert_eq!(app.undo.len(), 1, "nothing new, nothing to undo");
    app.step(true);
    assert!(app.doc.model.is_empty());
}

#[test]
fn the_inspector_follows_the_model() {
    let mut app = blocks(&TWO);
    app.sel = HashSet::from([Item::Inst(0)]);
    app.inspect();
    let faults = |app: &App| app.inspector.as_ref().map(|i| i.faults());
    assert_eq!(faults(&app), Some(0));
    app.open_group(0);
    let top = app.doc.model.faces().find(|(_, f)| f.n.z.abs() > 0.5).unwrap().0;
    app.edit(|m| m.erase_faces([top]));
    app.inspect_again();
    assert_eq!(faults(&app), Some(1));
    app.show_fault(0);
    app.show_fault(7);
    app.exit_group();
    app.inspect_again();
    assert_eq!(faults(&app), Some(1));
    app.step(true);
    app.inspect_again();
    assert_eq!(faults(&app), Some(0));
    // Undone to inside the group, where it happened.
    app.exit_group();
    app.sel = HashSet::from([Item::Inst(0)]);
    app.delete();
    app.inspect_again();
    assert_eq!(faults(&app), None);
}
