//! Everything reachable from a menu or a shortcut other than the tools.
//!
//! A new command is one `static` here (or next to its implementation) and one
//! `Entry::Cmd` line in a menu below; its shortcut then works by itself, and can be changed.

use super::App;
use super::{cutting, entities};
use super::clipboard::{COPY, CUT, PASTE, PASTE_IN_PLACE};
use super::exports;
use super::files::{self, Pending};
use super::imports;
use super::tools::*;
use super::{inspector, notes, sections, sheets, ui, views};
use eframe::egui::{Context, Key, Modifiers, Ui};

pub struct Command {
    pub tr: &'static str,
    pub en: &'static str,
    /// The first one is shown in the menu. Letters without Ctrl must not collide with a tool's.
    pub keys: &'static [(Modifiers, Key)],
    /// Greys the menu item; shortcuts reach `run` regardless.
    pub enabled: fn(&App) -> bool,
    /// For something that is on or off: gives it a check mark.
    pub on: Option<fn(&App) -> bool>,
    pub run: fn(&mut App, &Context),
}

pub enum Entry {
    Cmd(&'static Command),
    Tool(&'static ToolInfo),
    Sub(&'static Menu),
    Line,
    /// Anything else, drawn by hand.
    Custom(fn(&mut App, &mut Ui)),
}

pub struct Menu {
    pub tr: &'static str,
    pub en: &'static str,
    pub entries: &'static [Entry],
}

use Entry::{Cmd, Custom, Line, Sub, Tool};

pub static MENUS: &[Menu] = &[
    Menu {
        tr: "Dosya",
        en: "File",
        entries: &[
            Cmd(&NEW), Cmd(&OPEN), Custom(files::recent), Line,
            Cmd(&SAVE), Cmd(&SAVE_AS), Cmd(&files::SAVE_COPY), Cmd(&files::REVERT), Line,
            Cmd(&imports::IMPORT), Sub(&exports::MENU), Cmd(&sheets::PRINT),
        ],
    },
    Menu {
        tr: "Düzen",
        en: "Edit",
        entries: &[
            Cmd(&UNDO), Cmd(&REDO), Line,
            Cmd(&CUT), Cmd(&COPY), Cmd(&PASTE), Cmd(&PASTE_IN_PLACE), Line,
            Cmd(&SELECT_ALL), Cmd(&SELECT_NONE), Cmd(&INVERT), Cmd(&LASSO), Line,
            Cmd(&DELETE), Cmd(&notes::DELETE_GUIDES), Cmd(&HIDE), Sub(&UNHIDE), Cmd(&LOCK), Cmd(&UNLOCK), Line,
            Sub(&entities::SELECT), Cmd(&SOFTEN), Cmd(&UNSOFTEN), Cmd(&entities::DIVIDE), Cmd(&entities::WELD), Cmd(&entities::EXPLODE_CURVE),
            Cmd(&REVERSE), Cmd(&entities::ORIENT), Sub(&cutting::INTERSECT),
        ],
    },
    Menu { tr: "Grup", en: "Group", entries: &[Cmd(&GROUP), Cmd(&COMPONENT), Cmd(&CLOSE_GROUP), Cmd(&EXPLODE), Cmd(&MAKE_UNIQUE), Line, Sub(&entities::FLIP), Cmd(&entities::RESET_SCALE), Cmd(&entities::RESET_SKEW), Line, Sub(&cutting::SOLIDS), Cmd(&inspector::INSPECT)] },
    Menu {
        tr: "Görünüm",
        en: "View",
        entries: views::VIEW,
    },
    Menu { tr: "Kamera", en: "Camera", entries: views::CAMERA },
    Menu {
        tr: "Çizim",
        en: "Draw",
        entries: &[
            Tool(&line::INFO), Tool(&freehand::INFO), Line,
            Tool(&arc2::INFO), Tool(&arc::CENTRE), Tool(&arc::THREE), Tool(&arc::PIE), Line,
            Tool(&rect::INFO), Tool(&rotated_rect::INFO), Tool(&circle::INFO), Tool(&circle::POLYGON), Line,
            Tool(&letters::INFO),
        ],
    },
    Menu {
        tr: "Araçlar",
        en: "Tools",
        entries: &[
            Tool(&select::INFO), Tool(&lasso::INFO), Tool(&erase::INFO), Tool(&paint::INFO), Tool(&skin::INFO), Line,
            Tool(&move_tool::INFO), Tool(&rotate::INFO), Tool(&scale::INFO), Tool(&flip::INFO), Line,
            Tool(&push_pull::INFO), Tool(&follow_me::INFO), Tool(&offset::INFO), Sub(&cutting::SOLIDS), Line,
            Tool(&measure::INFO), Tool(&protractor::INFO), Tool(&axes::INFO), Line,
            Tool(&dimension::INFO), Tool(&text::INFO), Tool(&section::INFO),
        ],
    },
    Menu { tr: "Ayarlar", en: "Settings", entries: &[Custom(ui::menu::settings)] },
    Menu { tr: "Pencere", en: "Window", entries: &[Custom(ui::side::panel_switches), Line, Cmd(&ui::keys::PREFERENCES)] },
];

/// Right click in the viewport.
pub static CONTEXT: &[Entry] = &[
    Custom(ui::menu::edit_inside), Custom(sections::context),
    Cmd(&GROUP), Cmd(&COMPONENT), Cmd(&EXPLODE), Cmd(&MAKE_UNIQUE), Cmd(&inspector::INSPECT), Line,
    Cmd(&LOCK), Cmd(&UNLOCK), Line,
    Custom(ui::menu::particular),
    Sub(&entities::SELECT), Cmd(&REVERSE), Cmd(&entities::ORIENT), Sub(&entities::FLIP), Sub(&skin::MENU), Sub(&cutting::INTERSECT), Line,
    Cmd(&HIDE), Sub(&UNHIDE), Cmd(&SOFTEN), Cmd(&UNSOFTEN), Line,
    Cmd(&views::ZOOM_SELECTION), Line,
    Cmd(&DELETE),
];

pub static UNHIDE: Menu = Menu { tr: "Göster", en: "Unhide", entries: &[Cmd(&UNHIDE_SELECTED), Cmd(&UNHIDE_LAST), Cmd(&UNHIDE_ALL)] };

/// What no menu of the menu bar has but can be given a shortcut.
pub static ELSEWHERE: Menu = Menu {
    tr: "Sağ tık menüsü",
    en: "Context menu",
    entries: &[
        Cmd(&entities::FACE_IT), Cmd(&axes::ALIGN), Cmd(&notes::EDIT_TEXT), Cmd(&notes::MEASURED), Cmd(&notes::ROUND_KIND),
        Sub(&skin::MENU), Sub(&sections::MENU),
    ],
};

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

pub fn always(_: &App) -> bool {
    true
}
fn not_empty(app: &App) -> bool {
    !app.doc.is_empty()
}
fn selected(app: &App) -> bool {
    !app.sel.is_empty()
}
fn inst_selected(app: &App) -> bool {
    app.sel.iter().any(|i| matches!(i, crate::render::Item::Inst(_)))
}

macro_rules! command {
    ($name:ident, $tr:literal, $en:literal, $keys:expr, $enabled:expr, $run:expr) => {
        pub static $name: Command = Command { tr: $tr, en: $en, keys: $keys, enabled: $enabled, on: None, run: $run };
    };
}
/// A command with a check mark, always available.
macro_rules! toggle {
    ($name:ident, $tr:literal, $en:literal, $keys:expr, $on:expr, $run:expr) => {
        pub static $name: Command =
            Command { tr: $tr, en: $en, keys: $keys, enabled: |_| true, on: Some($on), run: $run };
    };
}
pub(super) use {command, toggle};

command!(NEW, "Yeni", "New", &[(CTRL, Key::N)], always, |a, ctx| a.request(Pending::New, ctx));
command!(OPEN, "Aç…", "Open…", &[(CTRL, Key::O)], always, |a, ctx| a.request(Pending::Open, ctx));
command!(SAVE, "Kaydet", "Save", &[(CTRL, Key::S)], always, |a, _| {
    a.save(false);
});
command!(CLOSE_GROUP, "Grubu kapat", "Close group", &[], |a| a.doc.depth() > 0, |a, _| {
    a.exit_group();
});
command!(SAVE_AS, "Farklı kaydet…", "Save as…", &[(CTRL_SHIFT, Key::S)], always, |a, _| {
    a.save(true);
});

command!(UNDO, "Geri al", "Undo", &[(CTRL, Key::Z)], |a| !a.undo.is_empty(), |a, _| a.step(true));
command!(REDO, "Yinele", "Redo", &[(CTRL, Key::Y), (CTRL_SHIFT, Key::Z)], |a| !a.redo.is_empty(), |a, _| a.step(false));
command!(SELECT_ALL, "Tümünü seç", "Select all", &[(CTRL, Key::A)], always, |a, _| a.select_all());
command!(SELECT_NONE, "Seçimi kaldır", "Select none", &[(CTRL, Key::T)], selected, |a, _| a.select_none());
command!(INVERT, "Seçimi ters çevir", "Invert selection", &[(CTRL_SHIFT, Key::I)], not_empty, |a, _| a.invert_selection());
command!(LASSO, "Kementle seç", "Lasso select", &[(SHIFT, Key::Space)], always, |a, _| a.set_tool(&lasso::INFO));
command!(HIDE, "Gizle", "Hide", &[], selected, |a, _| a.hide_selected());
command!(UNHIDE_SELECTED, "Seçileni", "Selected", &[], |a| a.any_hidden(&a.sel), |a, _| a.unhide_selected());
command!(UNHIDE_LAST, "Son gizleneni", "Last", &[], |a| a.doc.last_hidden() > 0, |a, _| a.unhide_group(false));
command!(UNHIDE_ALL, "Hepsini", "All", &[], |a| a.doc.last_hidden() > 0, |a, _| a.unhide_group(true));
command!(SOFTEN, "Kenarları yumuşat", "Soften edges", &[], |a| a.can_soften(true), |a, _| a.soften_selected(true));
command!(UNSOFTEN, "Kenarları sertleştir", "Unsoften edges", &[], |a| a.can_soften(false), |a, _| a.soften_selected(false));
command!(CONNECTED, "Bağlı olanları seç", "Select connected", &[], selected, |a, _| a.select_connected());
command!(DELETE, "Sil", "Delete", &[(NONE, Key::Delete)], selected, |a, _| a.delete());
command!(REVERSE, "Yüzeyleri ters çevir", "Reverse faces", &[], selected, |a, _| a.reverse());

command!(LOCK, "Kilitle", "Lock", &[], |a| a.any_locked(false), |a, _| a.lock_selected(true));
command!(UNLOCK, "Kilidi aç", "Unlock", &[], |a| a.any_locked(true), |a, _| a.lock_selected(false));

command!(GROUP, "Grup yap", "Make group", &[(CTRL, Key::G)], selected, |a, _| a.make_group(false));
command!(COMPONENT, "Bileşen yap", "Make component", &[(NONE, Key::G)], selected, |a, _| a.make_group(true));
command!(EXPLODE, "Dağıt", "Explode", &[(CTRL_SHIFT, Key::G)], inst_selected, |a, _| a.explode());
command!(MAKE_UNIQUE, "Bağımsız yap", "Make unique", &[], App::shared_selected, |a, _| a.make_unique());
