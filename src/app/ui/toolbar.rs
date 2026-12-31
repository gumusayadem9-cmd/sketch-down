//! Tool buttons, generated from `TOOLS`.

use crate::app::App;
use crate::app::tools::{TOOLS, ToolInfo};
use crate::icons::Icon;
use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{Color32, Key, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, vec2};

impl App {
    pub fn key_name(&self, k: Key) -> &'static str {
        if k == Key::Space { self.t("Boşluk", "Space") } else { k.name() }
    }

    /// Two columns, scrolling when the window is too low for all of them.
    pub fn toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        ScrollArea::vertical().scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.add_space(4.0);
            for (i, section) in TOOLS.iter().enumerate() {
                if i > 0 {
                    ui.add_space(1.0);
                    ui.separator();
                }
                for pair in section.chunks(2) {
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
        let (rect, r) = ui.allocate_exact_size(vec2(33.0, 32.0), Sense::click());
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
