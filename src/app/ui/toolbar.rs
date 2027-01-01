//! Tool buttons, generated from `TOOLS`.

use crate::app::App;
use crate::app::tools::{TOOLS, ToolInfo};
use crate::icons::Icon;
use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{Color32, Key, Rect, Role, ScrollArea, Sense, Separator, Ui, WidgetInfo, vec2};

const BUTTON: f32 = 33.0;
const ROW: f32 = 32.0;
const GAP: f32 = 2.0;
/// The line between two sections, with the room around it.
const DIVIDER: f32 = 7.0;
const MOST_COLUMNS: usize = 4;

/// As few columns as it takes to have all tools in sight at this height.
pub fn columns(height: f32) -> usize {
    (2..MOST_COLUMNS).find(|&n| tall(n) <= height).unwrap_or(MOST_COLUMNS)
}
fn tall(columns: usize) -> f32 {
    let rows: usize = TOOLS.iter().map(|s| s.len().div_ceil(columns)).sum();
    8.0 + rows as f32 * (ROW + GAP) + (TOOLS.len() - 1) as f32 * (DIVIDER + GAP)
}
pub fn width(columns: usize) -> f32 {
    columns as f32 * (BUTTON + GAP) - GAP + 16.0
}

impl App {
    pub fn key_name(&self, k: Key) -> &'static str {
        if k == Key::Space { self.t("Boşluk", "Space") } else { k.name() }
    }

    /// Scrolls, with a bar that says so, when the window is too low even for the most columns.
    pub fn toolbar(&mut self, ui: &mut Ui, columns: usize) {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ScrollArea::vertical().scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| {
            ui.add_space(4.0);
            for (i, section) in TOOLS.iter().enumerate() {
                if i > 0 {
                    ui.add_space(1.0);
                    ui.add(Separator::default().spacing(DIVIDER - 1.0));
                }
                for pair in section.chunks(columns) {
                    ui.horizontal(|ui| pair.iter().for_each(|t| self.tool_button(ui, t)));
                }
            }
        });
    }

    fn tool_button(&mut self, ui: &mut Ui, t: &'static ToolInfo) {
        let mut name = self.t(t.tr, t.en).to_owned();
        if let Some(k) = t.key {
            name += &format!(" ({})", self.key_name(k));
        }
        let (rect, r) = ui.allocate_exact_size(vec2(BUTTON, ROW), Sense::click());
        let on = self.tool_is(t);
        if on || r.hovered() {
            let c = if on { Color32::from_rgb(205, 224, 252) } else { Color32::from_rgb(230, 233, 237) };
            ui.painter().rect_filled(rect, 6.0, c);
        }
        let rect = Rect::from_center_size(rect.center(), vec2(24.0, 24.0));
        (t.icon)(&Icon::new(ui.painter(), rect, Color32::from_rgb(45, 52, 64)));
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
        if r.on_hover_text(name).clicked() {
            self.set_tool(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_window_gets_more_columns() {
        assert_eq!(columns(f32::INFINITY), 2);
        assert_eq!(columns(0.0), MOST_COLUMNS);
        for height in [500.0, 700.0, 745.0, 900.0, 1100.0] {
            let n = columns(height);
            assert!(n == MOST_COLUMNS || tall(n) <= height);
            assert!(n == 2 || tall(n - 1) > height);
        }
        assert!(columns(745.0) < MOST_COLUMNS, "all tools are seen in a window of 800 points");
    }
}
