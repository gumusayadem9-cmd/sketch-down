//! Pictures and drawings of the view.

use super::*;
use crate::camera::Projection;
use crate::export::drawing::{Drawing, Mark};
use crate::look::FaceStyle;
use crate::note::{Anchor, Note, What};
use crate::render::Item;
use eframe::egui::pos2;

/// A box with one of everything that has writing, seen from the south-east.
pub fn annotated() -> App {
    let mut app = cube();
    let at = |x, y, z| Anchor::free(dvec3(x, y, z));
    let notes = [
        What::Linear { ends: [at(0., 0., 0.), at(2., 0., 0.)], off: dvec3(0., -0.5, 0.), along: None, text: String::new() },
        What::Linear { ends: [at(2., 0., 0.), at(2., 0., 2.)], off: dvec3(0.5, 0., 0.), along: None, text: "h = <>".into() },
        What::Label { at: at(1., 1., 2.), off: dvec3(0.3, 0.3, 0.3), text: "Çatı şapı".into(), leader: true },
        What::Screen { at: [0.05, 0.05], text: "Ölçek yok\nDeneme".into() },
        What::Line { p: dvec3(0., 2.5, 0.), d: DVec3::X },
    ];
    app.edit_doc(|d| notes.into_iter().for_each(|n| _ = d.add_note(Note::new(n))));
    app.edit_doc(|d| _ = d.add_section(dvec3(1., 1.4, 1.), DVec3::Y, "Kesit"));
    app.camera.yaw = 1.9;
    app.fit();
    app.rebuild();
    if let Some(p) = std::env::var_os("ANNOTATED") {
        std::fs::write(p, app.doc.to_json().unwrap()).unwrap();
    }
    app
}

#[test]
fn pictures_carry_the_writing() {
    let mut app = annotated();
    app.sel.insert(Item::Note(0));
    let screen = app.rect;
    let (size, marks) = ([3000u32, 2400u32], app.paint_marks([3000, 2400]));
    assert_eq!((app.rect, marks.1), (screen, 3.0));
    let mut px = vec![0; 3000 * 2400 * 4];
    marks.0.stamp(&mut px, size, marks.1);
    // Ink within 30 points of a place on the screen.
    let ink = |p: Pos2| {
        let (x, y) = ((p.x * 3.) as usize, (p.y * 3.) as usize);
        (y.saturating_sub(90)..(y + 90).min(2400)).flat_map(|y| (x.saturating_sub(90)..(x + 90).min(3000)).map(move |x| (y * 3000 + x) * 4)).filter(|i| px[i + 3] > 200).count()
    };
    for s in &app.scene.signs {
        if let Some(p) = s.note.text_at() {
            assert!(ink(app.project(p).unwrap()) > 150, "{:?}", s.note.what);
        }
    }
    assert!(ink(app.scene.planes[0].corners.map(|c| app.project(c).unwrap())[0]) > 2000);
    assert!(ink(pos2(90., 60.)) > 500, "text on the screen");
    assert!(ink(pos2(500., 760.)) == 0);
}

fn lines(d: &Drawing) -> impl Iterator<Item = ([[f64; 2]; 2], f64, [u8; 4])> {
    d.marks.iter().filter_map(|m| if let Mark::Line { ends, width, color, .. } = m { Some((*ends, *width, *color)) } else { None })
}
fn composed(app: &mut App) -> (Drawing, bool) {
    let scenes = app.plain_scenes();
    let (d, under) = app.compose([&scenes[0], &scenes[1]]);
    (d, under.is_some())
}

#[test]
fn a_plan_has_its_true_size_on_paper() {
    let mut app = cube();
    app.camera.set_projection(Projection::Parallel, DVec3::ONE);
    (app.camera.yaw, app.camera.pitch) = (std::f64::consts::FRAC_PI_2, -std::f64::consts::FRAC_PI_2);
    app.fit();
    app.look.style.face = FaceStyle::HiddenLine;
    app.exports.sheet.scale = Some(20.0);
    let camera = app.camera;
    let (d, under) = composed(&mut app);
    assert!(!under && d.size == [297.0, 210.0] && app.camera == camera);
    // Two metres at 1:20 are ten centimetres, in the middle of the sheet; only the top is seen.
    let of = |k: usize| lines(&d).flat_map(move |l| l.0.map(|p| p[k])).fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
    for (k, mid) in [(0, 148.5), (1, 105.0)] {
        let (lo, hi) = of(k);
        assert!((lo - (mid - 50.0)).abs() < 1e-2 && (hi - (mid + 50.0)).abs() < 1e-2, "{lo} {hi}");
    }
    assert!(lines(&d).all(|(_, w, c)| (w - 0.5).abs() < 1e-6 && c == [20, 20, 22, 255]));
    // The scale is written in the corner.
    assert!(d.marks.iter().any(|m| matches!(m, Mark::Area { loops, .. } if loops[0][0][0] < 20.0 && loops[0][0][1] > 190.0)));
    // It does not depend on the window.
    app.rect = Rect::from_min_size(Pos2::ZERO, vec2(333.0, 777.0));
    assert_eq!(composed(&mut app).0.marks, d.marks);
}

#[test]
fn drawings_show_what_the_view_shows() {
    let mut app = annotated();
    let (d, under) = composed(&mut app);
    // Shaded faces need a picture below the lines.
    assert!(under && d.frame[2] <= 277.0 && d.frame[3] <= 190.0);
    let areas = d.marks.iter().filter(|m| matches!(m, Mark::Area { .. })).count();
    assert!(areas > 50, "letters: {areas}");
    let long = |[a, b]: [[f64; 2]; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    assert!(lines(&d).all(|l| long(l.0) < d.frame[2].hypot(d.frame[3]) + 1.0), "endless guides end with the picture");
    // X-ray adds the hidden edges, pale.
    let solid = lines(&d).count();
    app.look.style.xray = true;
    assert!(lines(&composed(&mut app).0).count() > solid + 3);
    if let Some(dir) = std::env::var_os("SAMPLES").map(std::path::PathBuf::from) {
        app.look.style.xray = false;
        let (mut d, _) = composed(&mut app);
        d.under = Some(([4, 2], [200, 220, 255, 255, 255, 210, 200, 255].repeat(4)));
        for ext in ["pdf", "svg"] {
            crate::app::sheets::write(&dir.join("sheet").with_extension(ext), &d).unwrap();
        }
    }
}

#[test]
fn styles_of_lines_reach_the_drawing() {
    let mut app = cube();
    app.camera.set_projection(Projection::Parallel, DVec3::ONE);
    app.fit();
    let exact: Vec<_> = lines(&composed(&mut app).0).collect();
    assert_eq!(exact.len(), 9);
    app.look.style.jitter = true;
    let d = composed(&mut app).0;
    let rough: Vec<_> = lines(&d).collect();
    assert_eq!(rough.len(), 27);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.5;
    assert!(rough.iter().all(|r| exact.iter().any(|e| near(r.0[0], e.0[0]) && near(r.0[1], e.0[1]))));
    app.look.style.jitter = false;
    app.look.style.by_axis = true;
    let d = composed(&mut app).0;
    for [r, g, b] in crate::gl::AXIS_COLORS {
        assert_eq!(lines(&d).filter(|l| l.2 == [r, g, b, 255]).count(), 3);
    }
}
