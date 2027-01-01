//! The tools. Each lives in its own file and is listed once in `TOOLS`.
//!
//! Points and directions a tool sees are in the coordinates of the group being
//! edited; lengths shown or typed are world lengths (see `Frame`).

pub mod arc;
pub mod arc2;
pub mod circle;
pub mod axes;
pub mod dimension;
pub mod divide;
mod entry;
pub mod erase;
pub mod flip;
pub mod follow_me;
pub mod freehand;
pub mod lasso;
pub mod letters;
pub mod line;
pub mod measure;
pub mod move_tool;
pub mod navigate;
pub mod paint;
pub mod offset;
pub mod protractor;
pub mod push_pull;
pub mod rect;
pub mod rotate;
pub mod rotated_rect;
pub mod scale;
pub mod section;
pub mod select;
mod shape;
pub mod skin;
pub mod solid;
mod still;
#[cfg(test)]
mod transform_tests;
pub mod text;
pub mod walk;

use super::snap::{Snap, Snapping};
use super::App;
use crate::icons::Icon;
use eframe::egui::{CursorIcon, Key, Modifiers, Painter, Pos2};

/// The toolbar, top to bottom; the inner lists are its sections.
pub static TOOLS: &[&[&ToolInfo]] = &[
    &[&select::INFO, &lasso::INFO],
    &[&line::INFO, &freehand::INFO],
    &[&rect::INFO, &rotated_rect::INFO, &circle::INFO, &circle::POLYGON],
    &[&arc2::INFO, &arc::CENTRE, &arc::THREE, &arc::PIE],
    &[&push_pull::INFO, &follow_me::INFO, &move_tool::INFO, &rotate::INFO, &scale::INFO, &flip::INFO, &offset::INFO, &erase::INFO],
    &[&paint::INFO, &skin::INFO],
    &[&measure::INFO, &protractor::INFO, &dimension::INFO, &text::INFO, &axes::INFO, &letters::INFO],
    &[&solid::SHELL, &solid::UNION, &solid::SUBTRACT, &solid::TRIM, &solid::INTERSECT, &solid::SPLIT],
    &[&section::INFO],
    &[&navigate::ORBIT, &navigate::PAN, &navigate::ZOOM, &navigate::ZOOM_WINDOW],
    &[&walk::POSITION, &walk::WALK, &navigate::LOOK],
];

/// How a tool is presented and created.
pub struct ToolInfo {
    pub tr: &'static str,
    pub en: &'static str,
    /// A letter or the space bar; rarer tools have none.
    pub key: Option<Key>,
    pub icon: fn(&Icon),
    pub make: fn() -> Box<dyn Tool>,
}

/// The pointer in the viewport.
#[derive(Clone, Copy)]
pub struct Pointer {
    pub pos: Pos2,
    pub snap: Snap,
    pub mods: Modifiers,
    /// Only for `release`: 1, 2 or 3 quick clicks.
    pub clicks: u32,
    /// Only for `release`: moved noticeably since the press.
    pub dragged: bool,
}

/// A tool keeps its state between uses, so settings such as a segment count can
/// simply be fields. While one of its methods runs it is taken out of the app.
pub trait Tool {
    /// Request explicit editing of the last segment, even after the pointer moved.
    fn edit_last_line(&mut self) {}
    /// Turkish and English text for the status bar.
    fn hint(&self) -> (&'static str, &'static str);

    /// The primary button went down.
    fn press(&mut self, _app: &mut App, _e: &Pointer) {}
    /// The pointer moved, with the button down or up, and no measurement is being typed.
    fn moved(&mut self, _app: &mut App, _e: &Pointer) {}
    /// The primary button went up. By default a drag works like two clicks.
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.dragged && self.busy() {
            app.clear_input();
            self.press(app, e);
        }
    }
    /// A measurement was entered. Returns false when it makes no sense here.
    fn typed(&mut self, _app: &mut App, _text: &str, _e: &Pointer) -> bool {
        false
    }
    /// A new value was entered for the operation this tool finished last, after which
    /// it called `App::offer_retype`. The document is back to what it was before that
    /// operation: do it again from remembered parameters, commit, and offer anew.
    /// On false the finished operation stays as it was. The text is passed on untouched.
    fn retyped(&mut self, _app: &mut App, _text: &str) -> bool {
        false
    }
    /// The tool was picked, or picked again; what its modifiers toggled goes back to normal.
    fn chosen(&mut self, _app: &mut App) {}
    /// Called on every frame, `dt` seconds after the last. True asks for another frame soon.
    fn tick(&mut self, _app: &mut App, _e: &Pointer, _dt: f64) -> bool {
        false
    }
    /// Ctrl was tapped. While an operation runs, a second call takes the change back.
    fn ctrl(&mut self, _app: &mut App) {}
    /// Changes the number of segments curves are drawn with, and returns the new one.
    /// The finished operation is then given it as if `24s` had been typed.
    fn segments(&mut self, _by: i32) -> Option<usize> {
        None
    }
    /// Alt was tapped.
    fn alt(&mut self, _app: &mut App) {}
    /// Shift went down.
    fn shift(&mut self, _app: &mut App) {}
    /// An arrow key chose this axis. Returns true to keep it from becoming a lock.
    fn arrow(&mut self, _app: &mut App, _axis: usize) -> bool {
        false
    }
    /// Abandons the operation in progress, putting a previewed document back.
    /// Must leave the tool ready for a fresh start.
    fn cancel(&mut self, _app: &mut App) {}

    /// An operation is between its first and last click.
    fn busy(&self) -> bool {
        false
    }
    /// What the box for measurements is for right now.
    fn measure(&self) -> (&'static str, &'static str) {
        ("Ölçü", "Measurements")
    }
    /// What the pointer's inference should refer to and ignore.
    fn snapping(&self) -> Snapping<'_> {
        Snapping::default()
    }

    /// Feedback around the pointer.
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        app.mark_snap(p, e);
    }
    /// Drawn even while the pointer is elsewhere.
    fn annotate(&self, _app: &App, _p: &Painter) {}
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Crosshair
    }
}

/// Stands in for a tool that is currently running.
struct Running;

impl Tool for Running {
    fn hint(&self) -> (&'static str, &'static str) {
        ("", "")
    }
}

impl App {
    pub(super) fn all_tools() -> Vec<(&'static ToolInfo, Box<dyn Tool>)> {
        // The last is only reached from a menu.
        TOOLS.iter().copied().flatten().copied().chain([&divide::INFO]).map(|i| (i, (i.make)())).collect()
    }
    pub fn tool(&self) -> &dyn Tool {
        &*self.tools[self.active].1
    }
    pub fn tool_is(&self, info: &'static ToolInfo) -> bool {
        std::ptr::eq(self.tools[self.active].0, info)
    }
    pub fn set_tool(&mut self, info: &'static ToolInfo) {
        if self.tool_is(info) {
            self.with_tool(|t, app| t.chosen(app));
            return;
        }
        if let Some(i) = self.tools.iter().position(|t| std::ptr::eq(t.0, info)) {
            self.cancel();
            self.active = i;
            self.infer.lines = Default::default();
            self.note.clear();
            self.reading.borrow_mut().clear();
            self.with_tool(|t, app| t.chosen(app));
        }
    }
    /// Switches to a tool that is already in the middle of something.
    pub fn start_tool(&mut self, info: &'static ToolInfo, tool: Box<dyn Tool>) {
        self.set_tool(info);
        self.cancel();
        self.tools[self.active].1 = tool;
    }
    /// Runs one of the active tool's methods. The tool may use the whole app, even switch tools.
    pub fn with_tool<R>(&mut self, f: impl FnOnce(&mut dyn Tool, &mut App) -> R) -> R {
        let i = self.active;
        let mut t = std::mem::replace(&mut self.tools[i].1, Box::new(Running));
        let r = f(&mut *t, self);
        if self.active != i {
            t.cancel(self);
        }
        self.tools[i].1 = t;
        r
    }
}
