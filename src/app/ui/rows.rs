//! Parts of the lists in the side panel: small switches, and names that turn into a text field.

use crate::icons::Icon;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{Key, Rect, Response, Role, Sense, TextEdit, Ui, WidgetInfo, vec2};

/// A small picture that can be clicked; paler when what it stands for is off.
pub fn mark(ui: &mut Ui, on: bool, icon: fn(&Icon), tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let k = if r.hovered() { 1.0 } else if on { 0.85 } else { 0.35 };
    let color = ui.visuals().text_color().gamma_multiply(k);
    icon(&Icon::new(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), color));
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tip));
    r.on_hover_text(tip)
}

/// A button with an icon, for the row above a list.
pub fn button(ui: &mut Ui, on: bool, icon: fn(&Icon), tip: &str) -> bool {
    let r = ui.add_enabled(on, eframe::egui::Button::new("").min_size(vec2(26.0, 24.0)));
    let color = ui.visuals().text_color().gamma_multiply(if on { 1.0 } else { 0.4 });
    icon(&Icon::new(ui.painter(), Rect::from_center_size(r.rect.center(), vec2(18.0, 18.0)), color));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, on, tip));
    r.on_hover_text(tip).clicked()
}

/// The field for a new name, with the old one selected. `Some` when done: the name, or
/// nothing after Esc.
pub fn name_field(ui: &mut Ui, text: &mut String) -> Option<Option<String>> {
    let r = TextEdit::singleline(text).desired_width(f32::INFINITY).show(ui);
    let (mut state, r) = (r.state, r.response.response);
    if r.lost_focus() {
        let name = text.trim();
        let keep = !name.is_empty() && !ui.input(|i| i.key_pressed(Key::Escape));
        return Some(keep.then(|| name.to_owned()));
    }
    if !r.has_focus() {
        r.request_focus();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), r.id);
    }
    None
}

pub const EYE: fn(&Icon) = |i| {
    i.line(&[(2., 12.), (7., 7.), (12., 5.5), (17., 7.), (22., 12.), (17., 17.), (12., 18.5), (7., 17.), (2., 12.)]);
    i.disc(12., 12., 3.2);
};
pub const SHUT: fn(&Icon) = |i| {
    i.line(&[(2., 11.), (7., 15.5), (12., 17.), (17., 15.5), (22., 11.)]);
    i.line(&[(6., 15.5), (4.5, 18.5)]);
    i.line(&[(12., 17.), (12., 20.5)]);
    i.line(&[(18., 15.5), (19.5, 18.5)]);
};
pub const LOCKED: fn(&Icon) = |i| {
    i.fill(&[(5., 11.), (19., 11.), (19., 21.), (5., 21.)]);
    i.line(&[(8., 11.), (8., 7.), (10., 4.), (14., 4.), (16., 7.), (16., 11.)]);
};
pub const OPEN: fn(&Icon) = |i| {
    i.fill(&[(5., 11.), (19., 11.), (19., 21.), (5., 21.)]);
    i.line(&[(8., 11.), (8., 6.), (10., 3.), (14., 3.), (16., 6.)]);
};
pub const PEN: fn(&Icon) = |i| {
    i.fill(&[(4., 20.), (5.5, 14.5), (16., 4.), (20., 8.), (9.5, 18.5)]);
    i.line(&[(13., 7.), (17., 11.)]);
};
/// Where a pen could be.
pub const NO_PEN: fn(&Icon) = |i| i.disc(12., 12., 2.0);
pub const PLUS: fn(&Icon) = |i| {
    i.line(&[(5., 12.), (19., 12.)]);
    i.line(&[(12., 5.), (12., 19.)]);
};
pub const FOLDER: fn(&Icon) = |i| i.fill(&[(3., 6.), (9., 6.), (11., 8.5), (21., 8.5), (21., 19.), (3., 19.)]);
/// A solid, for a group.
pub const GROUP: fn(&Icon) = |i| {
    i.fill(&[(4., 8.), (12., 4.), (20., 8.), (20., 16.), (12., 20.), (4., 16.)]);
    i.line(&[(4., 8.), (12., 12.), (20., 8.)]);
    i.line(&[(12., 12.), (12., 20.)]);
};
/// Four solids, for a component.
pub const COMPONENT: fn(&Icon) = |i| {
    for (x, y) in [(3., 3.), (13., 3.), (3., 13.), (13., 13.)] {
        i.fill(&[(x, y), (x + 8., y), (x + 8., y + 8.), (x, y + 8.)]);
    }
};
pub const DOWN: fn(&Icon) = |i| i.line(&[(6., 9.), (12., 16.), (18., 9.)]);
pub const RIGHT: fn(&Icon) = |i| i.line(&[(9., 6.), (16., 12.), (9., 18.)]);
/// Swatches, for colouring by tag.
pub const COLOURS: fn(&Icon) = |i| {
    i.fill(&[(3., 5.), (14., 5.), (14., 12.), (3., 12.)]);
    i.accent(&[(9., 15.), (20., 15.), (20., 20.), (9., 20.), (9., 15.)]);
};
