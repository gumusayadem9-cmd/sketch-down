//! The View and Camera menus.

use super::{App, entities, notes, sections};
use super::commands::{Command, Entry, Menu, command, toggle};
use super::tools::{axes, navigate, walk};
use crate::camera::Projection;
use crate::look::FaceStyle;
use Entry::{Cmd, Line, Sub, Tool};
use eframe::egui::{Key, Modifiers};
use std::f64::consts::{FRAC_PI_2, PI};

pub static VIEW: &[Entry] = &[
    Cmd(&AXES), Cmd(&axes::RESET), Cmd(&notes::GUIDES), Cmd(&GRID), Cmd(&HIDDEN), Cmd(&entities::HIDE_REST), Line,
    Cmd(&sections::PLANES), Cmd(&sections::CUTS), Cmd(&sections::FILL), Line,
    Cmd(&SHADOWS), Cmd(&FOG), Line,
    Sub(&Menu {
        tr: "Kenar stili",
        en: "Edge style",
        entries: &[Cmd(&EDGES), Cmd(&BACK_EDGES), Cmd(&PROFILES), Cmd(&DEPTH_CUE), Cmd(&EXTENSIONS), Cmd(&ENDPOINTS)],
    }),
    Sub(&Menu {
        tr: "Yüzey stili",
        en: "Face style",
        entries: &[
            Cmd(&XRAY), Line,
            Cmd(&WIREFRAME), Cmd(&HIDDEN_LINE), Cmd(&SHADED), Cmd(&TEXTURED), Cmd(&MONOCHROME),
        ],
    }),
    Line,
    Sub(&Menu {
        tr: "Sahneler",
        en: "Scenes",
        entries: &[Cmd(&PAGE_ADD), Cmd(&PAGE_UPDATE), Cmd(&PAGE_DELETE), Line, Cmd(&PAGE_BEFORE), Cmd(&PAGE_AFTER), Cmd(&PLAY)],
    }),
];

pub static CAMERA: &[Entry] = &[
    Cmd(&PREVIOUS), Cmd(&NEXT), Line,
    Sub(&Menu {
        tr: "Standart görünümler",
        en: "Standard views",
        entries: &[Cmd(&TOP), Cmd(&BOTTOM), Cmd(&FRONT), Cmd(&BACK), Cmd(&LEFT), Cmd(&RIGHT), Cmd(&ISO)],
    }),
    Line,
    Cmd(&PARALLEL), Cmd(&PERSPECTIVE), Cmd(&TWO_POINT), Line,
    Tool(&navigate::ORBIT), Tool(&navigate::PAN), Tool(&navigate::ZOOM), Cmd(&ZOOM_WINDOW),
    Cmd(&FIT), Cmd(&ZOOM_SELECTION), Line,
    Tool(&walk::POSITION), Tool(&walk::WALK), Tool(&navigate::LOOK),
];

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

fn always(_: &App) -> bool {
    true
}
fn has_pages(a: &App) -> bool {
    !a.doc.pages.is_empty()
}
fn on_page(a: &App) -> bool {
    a.tabs.current.is_some_and(|i| i < a.doc.pages.len())
}

toggle!(AXES, "Eksenler", "Axes", &[], |a| a.axes, |a, _| a.axes = !a.axes);
toggle!(GRID, "Izgara", "Grid", &[], |a| a.grid, |a, _| a.grid = !a.grid);
toggle!(HIDDEN, "Gizli geometri", "Hidden geometry", &[], |a| a.show_hidden, |a, _| {
    a.cancel();
    a.set_show_hidden(!a.show_hidden);
});
toggle!(SHADOWS, "Gölgeler", "Shadows", &[], |a| a.look.shadows.on, |a, _| a.look.shadows.on = !a.look.shadows.on);
toggle!(FOG, "Sis", "Fog", &[], |a| a.look.fog.on, |a, _| a.look.fog.on = !a.look.fog.on);

toggle!(EDGES, "Kenarlar", "Edges", &[], |a| a.look.style.edges, |a, _| a.restyle(|s| s.edges = !s.edges));
toggle!(BACK_EDGES, "Arka kenarlar", "Back edges", &[(NONE, Key::K)], |a| a.look.style.back_edges, |a, _| {
    a.restyle(|s| {
        s.back_edges = !s.back_edges;
        // The two show hidden edges in different ways.
        s.xray &= !s.back_edges;
    });
});
toggle!(PROFILES, "Dış hatlar", "Profiles", &[], |a| a.look.style.profiles, |a, _| a.restyle(|s| s.profiles = !s.profiles));
toggle!(DEPTH_CUE, "Derinlik vurgusu", "Depth cue", &[], |a| a.look.style.depth_cue, |a, _| {
    a.restyle(|s| s.depth_cue = !s.depth_cue);
});
toggle!(EXTENSIONS, "Uzatmalar", "Extensions", &[], |a| a.look.style.extensions, |a, _| {
    a.restyle(|s| s.extensions = !s.extensions);
});
toggle!(ENDPOINTS, "Uç noktalar", "Endpoints", &[], |a| a.look.style.endpoints, |a, _| {
    a.restyle(|s| s.endpoints = !s.endpoints);
});
toggle!(XRAY, "Röntgen (saydam)", "X-ray", &[], |a| a.look.style.xray, |a, _| {
    a.restyle(|s| {
        s.xray = !s.xray;
        s.back_edges &= !s.xray;
    });
});

macro_rules! face_style {
    ($name:ident, $tr:literal, $en:literal, $style:ident) => {
        toggle!($name, $tr, $en, &[], |a| a.look.style.face == FaceStyle::$style, |a, _| {
            a.restyle(|s| s.face = FaceStyle::$style);
        });
    };
}
face_style!(WIREFRAME, "Tel kafes", "Wireframe", Wireframe);
face_style!(HIDDEN_LINE, "Gizli çizgi", "Hidden line", HiddenLine);
face_style!(SHADED, "Gölgeli", "Shaded", Shaded);
face_style!(TEXTURED, "Dokulu gölgeli", "Shaded with textures", Textured);
face_style!(MONOCHROME, "Tek renk", "Monochrome", Monochrome);

command!(PAGE_ADD, "Sahne ekle", "Add scene", &[], always, |a, _| a.add_page());
command!(PAGE_UPDATE, "Sahneyi güncelle", "Update scene", &[], on_page, |a, _| {
    if let Some(i) = a.tabs.current {
        a.update_page(i);
    }
});
command!(PAGE_DELETE, "Sahneyi sil", "Delete scene", &[], on_page, |a, _| {
    if let Some(i) = a.tabs.current {
        a.delete_page(i);
    }
});
command!(PAGE_BEFORE, "Önceki sahne", "Previous scene", &[(NONE, Key::PageUp)], has_pages, |a, _| a.turn_page(-1));
command!(PAGE_AFTER, "Sonraki sahne", "Next scene", &[(NONE, Key::PageDown)], has_pages, |a, _| a.turn_page(1));
toggle!(PLAY, "Sahneleri oynat", "Play scenes", &[], |a| a.playing(), |a, _| a.play(!a.playing()));

command!(PREVIOUS, "Önceki görünüm", "Previous view", &[], |a| a.can_go(true), |a, _| a.go(true));
command!(NEXT, "Sonraki görünüm", "Next view", &[], |a| a.can_go(false), |a, _| a.go(false));

command!(TOP, "Üst", "Top", &[], always, |a, _| a.axis_view(FRAC_PI_2, -FRAC_PI_2));
command!(BOTTOM, "Alt", "Bottom", &[], always, |a, _| a.axis_view(FRAC_PI_2, FRAC_PI_2));
command!(FRONT, "Ön", "Front", &[], always, |a, _| a.axis_view(FRAC_PI_2, 0.0));
command!(RIGHT, "Sağ", "Right", &[], always, |a, _| a.axis_view(PI, 0.0));
command!(BACK, "Arka", "Back", &[], always, |a, _| a.axis_view(-FRAC_PI_2, 0.0));
command!(LEFT, "Sol", "Left", &[], always, |a, _| a.axis_view(0.0, 0.0));
command!(ISO, "İzometrik", "Isometric", &[], always, |a, _| a.iso_view());

macro_rules! projection {
    ($name:ident, $tr:literal, $en:literal, $p:ident) => {
        toggle!($name, $tr, $en, &[], |a| a.camera.projection == Projection::$p, |a, _| {
            a.set_projection(Projection::$p);
        });
    };
}
projection!(PARALLEL, "Paralel izdüşüm", "Parallel projection", Parallel);
projection!(PERSPECTIVE, "Perspektif", "Perspective", Perspective);
projection!(TWO_POINT, "İki noktalı perspektif", "Two-point perspective", TwoPoint);

command!(FIT, "Tümünü göster", "Zoom extents", &[(SHIFT, Key::Z)], always, |a, _| a.zoom_extents());
command!(ZOOM_WINDOW, "Pencereye yakınlaş", "Zoom window", &[(CTRL_SHIFT, Key::W)], always, |a, _| {
    a.set_tool(&navigate::ZOOM_WINDOW);
});
command!(ZOOM_SELECTION, "Seçime yakınlaş", "Zoom selection", &[], |a| !a.sel.is_empty(), |a, _| a.zoom_selection());
