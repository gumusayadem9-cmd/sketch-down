//! Keyboard, camera navigation, and passing pointer events to the active tool.

use super::App;
use super::commands;
use super::tools::{Pointer, TOOLS, navigate};
use super::snap::AXES;
use crate::units::Coordinates;
use eframe::egui::{self, Key, Modifiers, PointerButton, Pos2};
use glam::DVec3;

/// Letters and the space bar arrive as text, so that they do not interfere with typing a measurement.
fn is_text(m: Modifiers, k: Key) -> bool {
    m.is_none() && (k == Key::Space || k.name().len() == 1)
}
fn types(k: Key, c: char) -> bool {
    k == Key::Space && c == ' ' || k.name().eq_ignore_ascii_case(c.encode_utf8(&mut [0; 4]))
}

impl App {
    pub fn keys(&mut self, ctx: &egui::Context, e: &Pointer) {
        let mut used = vec![];
        let mut hit = |m: Modifiers, k: Key| {
            let hit = ctx.input_mut(|i| i.consume_key(m, k));
            used.extend(hit.then_some(k));
            hit
        };
        // egui ignores extra modifiers, so Ctrl+Shift+Z has to be tried before Ctrl+Z.
        for shift in [true, false] {
            for c in commands::all() {
                let mut keys = c.keys.iter().filter(|(m, k)| m.shift == shift && !is_text(*m, *k));
                if keys.any(|(m, k)| hit(*m, *k)) {
                    (c.run)(self, ctx);
                }
            }
        }
        if hit(Modifiers::NONE, Key::Escape) {
            self.escape();
        }
        if hit(Modifiers::NONE, Key::Backspace) && self.typed.pop().is_none() {
            self.delete();
        }
        for (k, i) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 1), (Key::ArrowUp, 2)] {
            if hit(Modifiers::NONE, k) {
                self.lock_axis(i);
            }
        }
        if hit(Modifiers::NONE, Key::ArrowDown) {
            self.lock_relation();
        }
        if hit(Modifiers::NONE, Key::Enter) {
            self.enter(e);
        }
        // AltGr, which many keyboards need for brackets, reports itself as Ctrl+Alt.
        let (down, alt) = ctx.input(|i| (i.modifiers.command && !i.modifiers.alt, i.modifiers.alt));
        if alt && !std::mem::replace(&mut self.alt_down, alt) {
            self.with_tool(|t, app| t.alt(app));
        }
        self.alt_down = alt;
        if down && !std::mem::replace(&mut self.cmd_down, down) {
            self.with_tool(|t, app| t.ctrl(app));
        }
        self.cmd_down = down;
        let text: String = ctx.input(|i| {
            if down {
                return String::new();
            }
            i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()
        });
        // Shift+Z also types a Z, which must not count as another shortcut.
        let text: String = text.chars().filter(|c| !used.iter().any(|k| types(*k, c.to_ascii_lowercase()))).collect();
        self.text(&text, ctx);
    }
    /// Digits start a measurement; until then letters are shortcuts.
    pub fn text(&mut self, text: &str, ctx: &egui::Context) {
        for c in text.chars().flat_map(char::to_lowercase) {
            // Dividing only makes sense for something already there, such as a finished copy.
            let starts = matches!(c, '.' | '-')
                || c == '/' && self.retypable
                || matches!(c, '[' | '<') && (self.retypable || self.tool().busy());
            if c.is_ascii_digit() || (self.typed.is_empty() && starts) {
                self.typed.push(c);
            } else if !self.typed.is_empty() {
                // Only in "5 1/2" does a space mean anything.
                let space = c == ' ' && self.typed.ends_with(|c: char| c.is_ascii_digit());
                if (space || ".,;x*mcsr/:'\"[]<>-".contains(c)) && self.typed.len() < 32 {
                    self.typed.push(c);
                }
            } else if let Some(k) =
                commands::all().find(|k| k.keys.iter().any(|(m, k)| is_text(*m, *k) && types(*k, c)))
            {
                (k.run)(self, ctx);
            } else if let Some(t) = TOOLS.iter().copied().flatten().find(|t| t.key.is_some_and(|k| types(k, c))) {
                self.set_tool(t);
            }
        }
    }
    /// Ends the operation in progress, else clears the selection, else leaves the group.
    fn escape(&mut self) {
        if !self.tool().busy() && self.typed.is_empty() {
            if !self.sel.is_empty() {
                self.sel.clear();
                self.stale = true;
            } else {
                self.exit_group();
            }
        }
        self.cancel();
    }
    /// The point meant by typed `[x,y,z]` or `<x,y,z>`: along the axes of the group being
    /// edited, in world lengths, from its origin or from `from`.
    pub fn coordinates(&self, text: &str, from: DVec3) -> Option<DVec3> {
        let (o, v) = match self.unit.parse_coordinates(text)? {
            Coordinates::At(v) => (DVec3::ZERO, v),
            Coordinates::By(v) => (from, v),
        };
        let f = self.frame();
        (0..3).try_fold(o, |p, i| Some(p + f.along(AXES[i], v[i])?))
    }
    /// Hands the typed measurement to the operation in progress, else to the last one.
    pub fn enter(&mut self, e: &Pointer) {
        let text = std::mem::take(&mut self.typed);
        if text.is_empty() {
            return;
        }
        let busy = self.tool().busy();
        // A line chain is busy with its next segment, but until that has a direction
        // a length can only mean the segment just drawn.
        let done = (!busy && self.retype(&text))
            || self.with_tool(|t, app| t.typed(app, &text, e))
            || (busy && self.retype(&text));
        if !done {
            self.note = format!("{}: {text}", self.t("Geçersiz ölçü", "Invalid measurement"));
        }
    }

    // ---- pointer -----------------------------------------------------------------

    /// A pointer event with the active tool's inference applied.
    pub fn pointer(&self, pos: Pos2, mods: Modifiers) -> Pointer {
        Pointer { pos, snap: self.snap(pos, &self.tool().snapping()), mods, clicks: 1, dragged: false }
    }
    pub fn pointer_moved(&mut self, e: &Pointer) {
        if self.typed.is_empty() {
            self.with_tool(|t, app| t.moved(app, e));
        }
    }
    pub fn pointer_down(&mut self, e: &Pointer) {
        self.press = Some(e.pos);
        self.clear_input();
        self.retypable = false;
        self.notice_click(e);
        self.with_tool(|t, app| t.press(app, e));
    }
    pub fn pointer_up(&mut self, e: Pointer, clicks: u32) {
        // Ignore releases of presses that began outside the viewport.
        if let Some(from) = self.press.take() {
            let e = Pointer { clicks, dragged: e.pos.distance(from) > 6.0, ..e };
            self.with_tool(|t, app| t.release(app, &e));
        }
    }

    // ---- camera --------------------------------------------------------------------

    pub fn navigate(&mut self, ui: &egui::Ui, r: &egui::Response) {
        let (delta, mods, scroll, zoom) =
            ui.input(|i| (i.pointer.delta(), i.modifiers, i.smooth_scroll_delta().y, i.zoom_delta()));
        let by = |b| r.dragged_by(b);
        let left = by(PointerButton::Primary);
        let mid = by(PointerButton::Middle) || by(PointerButton::Secondary);
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            self.pivot = self.focus(p);
        }
        if (left && self.tool_is(&navigate::PAN)) || (mid && mods.shift) {
            self.camera.pan(self.pivot, delta.x as f64, delta.y as f64, self.rect);
        } else if (left && self.tool_is(&navigate::ORBIT)) || mid {
            self.camera.orbit(self.pivot, delta.x as f64 * 0.007, delta.y as f64 * 0.007);
        }
        if let Some(p) = r.hover_pos() {
            let f = (-scroll as f64 * 0.004).exp() / zoom as f64;
            if (f - 1.0).abs() > 1e-6 {
                self.camera.zoom(self.focus(p), f);
            }
        }
    }
}
