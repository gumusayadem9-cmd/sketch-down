//! Everything reachable from a menu or a shortcut other than the tools.
//!
//! A new command is one `static` here (or next to its implementation) and one
//! `Entry::Cmd` line in a menu below; its shortcut then works by itself.

use super::App;
use super::clipboard::{COPY, CUT, PASTE, PASTE_IN_PLACE};
use super::files::Pending;
use super::tools::lasso;
use super::ui;
use eframe::egui::{Context, Key, Modifiers, Ui};
use std::f64::consts::FRAC_PI_2;

pub struct Command {
    pub tr: &'static str,
    pub en: &'static str,
    /// The first one is shown in the menu. Letters without Ctrl must not collide with a tool's.
    pub keys: &'static [(Modifiers, Key)],
    /// Greys the menu item; shortcuts reach `run` regardless.
    pub enabled: fn(&App) -> bool,
    pub run: fn(&mut App, &Context),
}

pub enum Entry {
    Cmd(&'static Command),
    Line,
    /// Anything else, drawn by hand.
    Custom(fn(&mut App, &mut Ui)),
}

pub struct Menu {
    pub tr: &'static str,
    pub en: &'static str,
    pub entries: &'static [Entry],
}

use Entry::{Cmd, Custom, Line};

pub static MENUS: &[Menu] = &[
    Menu {
        tr: "Dosya",
        en: "File",
        entries: &[
            Cmd(&NEW), Cmd(&OPEN), Line,
            Cmd(&SAVE), Cmd(&SAVE_AS), Line,
            Cmd(&EXPORT_STL), Cmd(&EXPORT_OBJ),
        ],
    },
    Menu {
        tr: "Düzen",
        en: "Edit",
        entries: &[
            Cmd(&UNDO), Cmd(&REDO), Line,
            Cmd(&CUT), Cmd(&COPY), Cmd(&PASTE), Cmd(&PASTE_IN_PLACE), Line,
            Cmd(&SELECT_ALL), Cmd(&SELECT_NONE), Cmd(&INVERT), Cmd(&LASSO), Line,
            Cmd(&DELETE), Cmd(&HIDE), Custom(ui::menu::unhide), Cmd(&SOFTEN), Cmd(&UNSOFTEN), Cmd(&REVERSE),
        ],
    },
    Menu { tr: "Grup", en: "Group", entries: &[Cmd(&GROUP), Cmd(&COMPONENT), Cmd(&EXPLODE), Cmd(&MAKE_UNIQUE)] },
    Menu {
        tr: "Görünüm",
        en: "View",
        entries: &[
            Cmd(&FIT), Line,
            Cmd(&ISO), Cmd(&TOP), Cmd(&FRONT), Cmd(&RIGHT), Cmd(&BACK), Cmd(&LEFT), Line,
            Custom(ui::menu::grid_switch), Custom(ui::menu::hidden_switch),
        ],
    },
    Menu { tr: "Ayarlar", en: "Settings", entries: &[Custom(ui::menu::settings)] },
];

/// Right click in the viewport.
pub static CONTEXT: &[Entry] = &[
    Custom(ui::menu::edit_inside),
    Cmd(&GROUP), Cmd(&COMPONENT), Cmd(&EXPLODE), Cmd(&MAKE_UNIQUE), Line,
    Cmd(&CONNECTED), Cmd(&REVERSE), Line,
    Cmd(&HIDE), Custom(ui::menu::unhide), Cmd(&SOFTEN), Cmd(&UNSOFTEN), Line,
    Cmd(&DELETE),
];

pub static UNHIDE: &[Entry] = &[Cmd(&UNHIDE_SELECTED), Cmd(&UNHIDE_LAST), Cmd(&UNHIDE_ALL)];

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

fn always(_: &App) -> bool {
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
        pub static $name: Command = Command { tr: $tr, en: $en, keys: $keys, enabled: $enabled, run: $run };
    };
}

command!(NEW, "Yeni", "New", &[(CTRL, Key::N)], always, |a, ctx| a.request(Pending::New, ctx));
command!(OPEN, "Aç…", "Open…", &[(CTRL, Key::O)], always, |a, ctx| a.request(Pending::Open, ctx));
command!(SAVE, "Kaydet", "Save", &[(CTRL, Key::S)], always, |a, _| {
    a.save(false);
});
command!(SAVE_AS, "Farklı kaydet…", "Save as…", &[(CTRL_SHIFT, Key::S)], always, |a, _| {
    a.save(true);
});
command!(EXPORT_STL, "STL olarak aktar…", "Export STL…", &[], not_empty, |a, _| a.export("stl"));
command!(EXPORT_OBJ, "OBJ olarak aktar…", "Export OBJ…", &[], not_empty, |a, _| a.export("obj"));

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

command!(GROUP, "Grup yap", "Make group", &[(CTRL, Key::G)], selected, |a, _| a.make_group(false));
command!(COMPONENT, "Bileşen yap", "Make component", &[(NONE, Key::G)], selected, |a, _| a.make_group(true));
command!(EXPLODE, "Dağıt", "Explode", &[(CTRL_SHIFT, Key::G)], inst_selected, |a, _| a.explode());
command!(MAKE_UNIQUE, "Bağımsız yap", "Make unique", &[], App::shared_selected, |a, _| a.make_unique());

command!(FIT, "Tümünü göster", "Zoom to fit", &[(SHIFT, Key::Z)], always, |a, _| a.fit());
command!(ISO, "İzometrik", "Isometric", &[], always, |a, _| a.view(1.05, -0.45));
command!(TOP, "Üst", "Top", &[], always, |a, _| a.view(FRAC_PI_2, -FRAC_PI_2 + 1e-4));
command!(FRONT, "Ön", "Front", &[], always, |a, _| a.view(FRAC_PI_2, 0.0));
command!(RIGHT, "Sağ", "Right", &[], always, |a, _| a.view(2.0 * FRAC_PI_2, 0.0));
command!(BACK, "Arka", "Back", &[], always, |a, _| a.view(-FRAC_PI_2, 0.0));
command!(LEFT, "Sol", "Left", &[], always, |a, _| a.view(0.0, 0.0));

/// Every command that appears in the menu bar.
pub fn all() -> impl Iterator<Item = &'static Command> {
    MENUS.iter().flat_map(|m| m.entries).filter_map(|e| if let Cmd(c) = e { Some(*c) } else { None })
}

impl Command {
    /// "Ctrl+Shift+G"
    pub fn shortcut(&self) -> String {
        let Some((m, k)) = self.keys.first() else { return String::new() };
        let key = if *k == Key::Delete { "Del" } else { k.name() };
        format!("{}{}{key}", if m.command { "Ctrl+" } else { "" }, if m.shift { "Shift+" } else { "" })
    }
}
