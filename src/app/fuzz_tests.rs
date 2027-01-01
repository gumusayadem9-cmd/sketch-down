//! Random use of the whole program, checking after every step what must always hold.

use super::*;
use crate::model::fuzz::{Dice, runs};
use commands::Command;
use eframe::egui::{Context, Modifiers};
use glam::dvec3;
use tools::TOOLS;

/// Commands that ask for a file, or only change the view.
const LEFT_OUT: [&str; 13] = ["New", "Open…", "Save", "Save as…", "Save a copy as…", "Import…", "Picture (.png)…", "COLLADA (.dae)…", "OBJ + MTL…", "glTF (.glb)…", "STL (3D printing)…", "DXF (CAD)…", "Selection only"];
/// What may change the document without a step to undo.
const NO_STEP: [&str; 8] = ["Play scenes", "enter", "exit", "escape", "go to scene", "select in tree", "Previous scene", "Next scene"];

fn commands() -> Vec<&'static Command> {
    fn of(entries: &'static [commands::Entry], out: &mut Vec<&'static Command>) {
        for e in entries {
            match e {
                commands::Entry::Cmd(c) => out.push(c),
                commands::Entry::Sub(m) => of(m.entries, out),
                _ => {}
            }
        }
    }
    let mut v = vec![];
    commands::MENUS.iter().for_each(|m| of(m.entries, &mut v));
    of(commands::CONTEXT, &mut v);
    of(commands::UNHIDE.entries, &mut v);
    v.retain(|c| !LEFT_OUT.contains(&c.en));
    v
}

/// A place worth clicking, in active coordinates.
fn spot(app: &App, d: &mut Dice) -> DVec3 {
    let m = &app.doc.model;
    let verts: Vec<DVec3> = m.verts().map(|v| v.1).collect();
    let edges: Vec<(DVec3, DVec3)> = m.edges().map(|(_, e)| (m.v(e.a), m.v(e.b))).collect();
    let faces: Vec<u32> = m.faces().map(|f| f.0).collect();
    let near = app.frame().local(app.bounds().map_or(DVec3::ZERO, |(a, b)| a + (b - a) * dvec3(d.unit(), d.unit(), d.unit())));
    match d.below(8) {
        0 | 1 => d.pick(&verts).copied().unwrap_or(near),
        2 | 3 => d.pick(&edges).map_or(near, |(a, b)| a.lerp(*b, [0.5, 0.25, d.unit()][d.below(3)])),
        4 | 5 => d.pick(&faces).map_or(near, |f| {
            let f = m.face(*f).unwrap();
            let t = m.triangles(f);
            d.pick(&t).map_or(near, |t| {
                let (x, y) = (0.1 + 0.4 * d.unit(), 0.1 + 0.4 * d.unit());
                m.v(t[0]) * (1. - x - y) + m.v(t[1]) * x + m.v(t[2]) * y
            })
        }),
        6 => near,
        _ => dvec3(d.unit() * 6. - 3., d.unit() * 6. - 3., 0.),
    }
}
fn pointer(app: &mut App, p: DVec3, m: Modifiers) -> Option<tools::Pointer> {
    if app.stale || app.stale_rest {
        app.rebuild();
    }
    if app.project(p).is_none() {
        app.fit();
    }
    let pos = app.project(p)?;
    app.rect.contains(pos).then(|| app.pointer(pos, m))
}
fn click(app: &mut App, p: DVec3, m: Modifiers, n: u32) {
    let Some(e) = pointer(app, p, m) else { return };
    app.pointer_moved(&e);
    let Some(e) = pointer(app, p, m) else { return };
    app.pointer_down(&e);
    let Some(e) = pointer(app, p, m) else { return };
    app.pointer_up(e, n);
}

const SIZES: [&str; 24] = [
    "99999999999999999999999999999", "9999999999999999999999999x",
    "1", "0.5", "2;1", "-0.5", "-1", "45", "90", "3x", "/3", "8s", "0", "0.001", "1;1;2", "-1;1", "[1;0;1]", "<0.5;0.5;0>", "30", "1e9", "99999999", "0.00001", "2:3", "1;0.5",
];

fn tool(app: &mut App, d: &mut Dice) -> String {
    let all: Vec<_> = TOOLS.iter().copied().flatten().copied().collect();
    // The ones that make something, more often.
    let t = if d.below(3) == 0 { *d.pick(&all).unwrap() } else { all[2 + d.below(18)] };
    app.set_tool(t);
    let mut log = format!("{}:", t.en);
    for _ in 0..1 + d.below(4) {
        let p = spot(app, d);
        let m = [Modifiers::NONE, Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND, Modifiers::ALT][d.below(6)];
        match d.below(12) {
            0 => {
                app.with_tool(|t, app| t.ctrl(app));
                log += " ctrl";
            }
            1 => {
                app.with_tool(|t, app| t.alt(app));
                log += " alt";
            }
            2 => {
                let i = d.below(3);
                if !app.with_tool(|t, app| t.arrow(app, i)) {
                    app.lock_axis(i);
                }
                log += &format!(" arrow {i}");
            }
            3 => {
                click(app, p, m, 2);
                log += &format!(" double {p}");
            }
            4..7 => {
                let text = *d.pick(&SIZES).unwrap();
                if let Some(e) = pointer(app, p, m) {
                    app.pointer_moved(&e);
                    app.text(text, &Context::default());
                    app.enter(&e);
                    app.typed.clear();
                }
                log += &format!(" type {text} at {p}");
            }
            _ => {
                click(app, p, m, 1);
                log += &format!(" click {p}");
            }
        }
    }
    app.cancel();
    log
}

/// Does something a user can do and says what.
fn act(app: &mut App, d: &mut Dice, all: &[&'static Command]) -> String {
    let ctx = Context::default();
    match d.below(20) {
        0..9 => tool(app, d),
        9..11 => {
            app.sel = app.everything().into_iter().collect();
            let mut v: Vec<Item> = app.sel.iter().copied().collect();
            v.sort_by_key(|i| format!("{i:?}"));
            let share = [1.0, 0.5, 0.15][d.below(3)];
            app.sel = v.into_iter().filter(|_| d.unit() < share).collect();
            app.stale = true;
            "choose".into()
        }
        11..16 => {
            let c = *d.pick(all).unwrap();
            if (c.enabled)(app) {
                (c.run)(app, &ctx);
            }
            c.en.into()
        }
        16 => {
            let n = app.doc.insts.len();
            if n > 0 && d.below(3) > 0 {
                app.open_group(d.below(n) as u32);
                "enter".into()
            } else {
                app.exit_group();
                "exit".into()
            }
        }
        17 => match d.below(6) {
            0 => {
                app.add_page();
                "add scene".into()
            }
            1 if !app.doc.pages.is_empty() => {
                app.go_page(d.below(app.doc.pages.len()));
                "go to scene".into()
            }
            2 => {
                app.tag_anew();
                "new tag".into()
            }
            3 => {
                let id = app.doc.tags.list.first().map_or(0, |t| t.id);
                app.edit_tags(|t| t.tag_mut(id, |t| t.visible = !t.visible));
                "switch tag".into()
            }
            4 => {
                app.resize_all([0.5, 2.0, 1e-9][d.below(3)]);
                "resize".into()
            }
            _ => {
                let id = app.doc.tags.list.first().map_or(0, |t| t.id);
                if id > 0 {
                    app.remove_tag(id);
                }
                "remove tag".into()
            }
        },
        18 => {
            // The tree: two random ways into it.
            let mut way = || {
                let (mut at, mut w) = (0, vec![]);
                while let Some(k) = Some(app.doc.inside(at).len()).filter(|n| *n > 0) {
                    let i = d.below(k);
                    w.push(i);
                    at = app.doc.inside(at)[i].def;
                    if d.below(2) == 0 {
                        break;
                    }
                }
                w
            };
            let (a, b) = (way(), way());
            match d.below(4) {
                0 | 1 => {
                    app.move_into(&a, &b);
                    format!("move {a:?} into {b:?}")
                }
                2 if !a.is_empty() => {
                    app.hide_at(&a, true);
                    format!("hide {a:?}")
                }
                3 => {
                    app.select_at(&a, Modifiers::NONE);
                    "select in tree".into()
                }
                _ => "nothing".into(),
            }
        }
        _ => {
            app.escape();
            "escape".into()
        }
    }
}

fn defs(app: &App) -> Vec<(DVec3, &crate::model::Model)> {
    app.doc.flat().into_iter().map(|(m, xf)| (xf.translation, m)).collect()
}
fn saved(app: &App) -> String {
    app.doc.to_json().expect("can be written")
}
fn differ(a: &serde_json::Value, b: &serde_json::Value, at: &str) -> Option<String> {
    use serde_json::Value::{Array, Number, Object};
    match (a, b) {
        // Curves may be numbered anew.
        (Number(x), Number(y)) if at.ends_with("/group") => ((x.as_u64() > Some(0)) != (y.as_u64() > Some(0))).then(|| format!("{at}: {x} {y}")),
        (Number(x), Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            // A camera that far away is not read.
            let far = at.contains("/camera/") && x.abs() > 1e7;
            (!far && (x - y).abs() > 1e-12 * x.abs().max(1.0)).then(|| format!("{at}: {x} {y}"))
        }
        (Array(x), Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (x, y))| differ(x, y, &format!("{at}/{i}"))),
        // A scene gives what it hides a key to know it by, which may stay.
        (Object(x), Object(y)) => x.keys().chain(y.keys()).filter(|k| *k != "key" && *k != "axes").find_map(|k| {
            let none = &serde_json::Value::Null;
            differ(x.get(k).unwrap_or(none), y.get(k).unwrap_or(none), &format!("{at}/{k}"))
        }),
        _ => (a != b).then(|| format!("{at}: {} {}", a.to_string().chars().take(200).collect::<String>(), b.to_string().chars().take(200).collect::<String>())),
    }
}
fn compare(a: &str, b: &str) -> Option<String> {
    differ(&serde_json::from_str(a).unwrap(), &serde_json::from_str(b).unwrap(), "")
}
fn check(app: &App) -> Option<String> {
    // Nothing stays exact in a model a million metres wide.
    let wide = defs(app).iter().any(|(at, m)| at.abs().max_element() > 1e6 || m.verts().any(|v| v.1.abs().max_element() > 1e6));
    for (_, m) in defs(app) {
        if let Some(e) = m.fault().filter(|_| !wide).or_else(|| m.doubled().filter(|_| std::env::var("DOUBLED").is_ok())) {
            return Some(e);
        }
    }
    let text = saved(app);
    match Doc::from_json(&text) {
        Err(e) => Some(format!("cannot be opened again: {e}")),
        Ok(mut back) => {
            back.go(app.doc.path());
            // Numbers may come back changed in their last digit.
            compare(&text, &back.to_json().unwrap()).filter(|_| !wide).map(|e| format!("differs after loading: {e}"))
        }
    }
}

fn session(seed: u64, all: &[&'static Command], log: &mut Vec<String>) -> Result<(), String> {
    let mut d = Dice(seed);
    let mut app = if d.below(4) == 0 { super::tests::skewed() } else { super::tests::cube() };
    // What the fixture did last is not to be corrected by typing.
    app.cancel();
    for _ in 0..25 {
        let (was, steps) = (saved(&app), app.undo.len());
        let locked: Vec<_> = app.doc.insts.iter().filter(|i| i.locked).map(|i| (i.def, i.xf, i.color)).collect();
        let what = act(&mut app, &mut d, all);
        log.push(what.clone());
        app.cancel();
        if app.stale || app.stale_rest {
            app.rebuild();
        }
        if let Some(e) = check(&app) {
            return Err(e);
        }
        let now = saved(&app);
        let free = ["Undo", "Redo"].contains(&&what[..]) || NO_STEP.contains(&&what[..]);
        let moves = ["Unlock", "Reset the axes", "Align the axes to this", "resize", "Axes", "Make component"];
        if !free && !moves.iter().any(|m| what.starts_with(m)) && !what.starts_with("move") && what != "Explode" {
            let left: Vec<_> = app.doc.insts.iter().map(|i| (i.def, i.xf, i.color)).collect();
            if app.doc.path().is_empty() && what != "Make group" && locked.iter().any(|l| !left.contains(l)) {
                return Err("something locked has changed".into());
            }
        }
        if free || now == was {
            continue;
        }
        if app.undo.len() <= steps {
            return Err("changed without a step to undo".into());
        }
        let n = app.undo.len() - steps;
        let here = app.doc.path().to_vec();
        (0..n).for_each(|_| app.step(true));
        if let Some(e) = compare(&was, &saved(&app)) {
            return Err(format!("undo ({n}) does not lead back: {e}"));
        }
        (0..n).for_each(|_| app.step(false));
        if saved(&app) != now || app.doc.path() != here {
            return Err("redo does not lead forward again".into());
        }
    }
    Ok(())
}

#[test]
fn random_use_keeps_everything_sound() {
    let all = commands();
    let mut bad = vec![];
    let quiet = std::env::var("FUZZ").is_ok();
    for seed in runs(60) {
        let mut log = vec![];
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session(seed, &all, &mut log)));
        let e = match r {
            Ok(Ok(())) => continue,
            Ok(Err(e)) => e,
            Err(p) => format!("PANIC {}", p.downcast_ref::<String>().cloned().or(p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()),
        };
        if quiet {
            println!("== seed {seed}: {e}\n   {}", log.join("\n   "));
        }
        bad.push(format!("seed {seed}: {e}\n{}", log.join("\n")));
    }
    assert!(bad.is_empty(), "{} failed, first:\n{}", bad.len(), bad[0]);
}

/// Changes some values of a document at random.
fn damage(v: &mut serde_json::Value, d: &mut Dice, share: f64) {
    use serde_json::{Value, json};
    match v {
        Value::Array(a) => {
            if !a.is_empty() && d.unit() < share {
                let i = d.below(a.len());
                match d.below(4) {
                    0 => _ = a.remove(i),
                    1 => a.insert(i, a[d.below(a.len())].clone()),
                    2 => a.swap(i, 0),
                    _ => a.truncate(i),
                }
            }
            a.iter_mut().for_each(|v| damage(v, d, share));
        }
        Value::Object(o) => {
            o.iter_mut().filter(|(k, _)| *k != "version").for_each(|(_, v)| damage(v, d, share));
            if !o.is_empty() && d.unit() < share {
                let k = o.keys().nth(d.below(o.len())).unwrap().clone();
                if k != "version" && k != "defs" {
                    o.remove(&k);
                }
            }
        }
        _ if d.unit() < share => {
            let others = [json!(0), json!(1), json!(2), json!(3), json!(7), json!(-1), json!(u32::MAX), json!(u64::MAX), json!(1e300), json!(-1e-300), json!(0.5), json!(null), json!(true), json!("x"), json!(1e9)];
            *v = d.pick(&others).unwrap().clone();
        }
        _ => {}
    }
}

#[test]
fn damaged_documents_are_refused_or_can_be_used() {
    let all = commands();
    let (mut bad, mut opened) = (vec![], 0);
    for seed in runs(100) {
        let mut d = Dice(seed ^ 0xabcd_0000);
        let mut log = vec![];
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut app = if d.below(2) == 0 { super::tests::skewed() } else { super::tests::cube() };
            (0..8).for_each(|_| _ = act(&mut app, &mut d, &all));
            app.cancel();
            let text = saved(&app);
            let mut any = 0;
            for share in [0.0005, 0.002, 0.01] {
                let mut v = serde_json::from_str(&text).unwrap();
                damage(&mut v, &mut d, share);
                let Ok(doc) = Doc::from_json(&v.to_string()) else { continue };
                any += 1;
                let mut app = App::headless();
                app.start_with(doc);
                app.rebuild();
                for _ in 0..12 {
                    log.push(act(&mut app, &mut d, &all));
                }
                app.cancel();
                saved(&app);
            }
            any
        }));
        match r {
            Ok(n) => opened += n,
            Err(p) => {
                let why = p.downcast_ref::<String>().cloned().or(p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                bad.push(format!("seed {seed}: {why}\n   {}", log.join("\n   ")));
            }
        }
    }
    if std::env::var("FUZZ").is_ok() {
        bad.iter().for_each(|b| println!("== {b}"));
        println!("{opened} damaged documents were opened");
    }
    assert!(bad.is_empty(), "{} failed, first:\n{}", bad.len(), bad[0]);
}

/// Scenes know edges and faces by number only, and a change of the model can number them anew.
#[test]
#[ignore = "open: needs lasting names for edges and faces, as groups have, and a change of the file"]
fn a_scene_hides_what_it_hid_before() {
    let mut app = App::headless();
    let [a, b, c] = [1., 2., 3.].map(|y| (dvec3(0., y, 0.), dvec3(1., y, 0.)));
    [a, b, c].iter().for_each(|l| app.edit(|m| m.draw(&[*l], false)));
    let at = |app: &App, l: (DVec3, DVec3)| app.doc.model.edges().find(|(_, e)| app.doc.model.v(e.a) == l.0 || app.doc.model.v(e.b) == l.0).unwrap().0;
    let (first, second) = (at(&app, a), at(&app, b));
    app.hide(&[Item::Edge(second)].into());
    app.add_page();
    app.unhide_group(true);
    app.edit(|m| m.erase_edges(&[first].into()));
    // Two ends are joined, which leaves no gaps in the list.
    app.edit(|m| {
        let end = m.verts().find(|v| v.1 == c.0).unwrap().0;
        m.translate(&[end].into(), b.1 - c.0);
    });
    app.go_page(0);
    let hidden: Vec<DVec3> = app.doc.model.edges().filter(|(_, e)| e.hidden > 0).map(|(_, e)| app.doc.model.v(e.a).min(app.doc.model.v(e.b))).collect();
    assert_eq!(hidden, [b.0]);
}
