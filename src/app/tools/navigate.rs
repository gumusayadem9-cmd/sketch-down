//! Orbit and pan. Dragging itself is handled by `App::navigate`, because the
//! middle and right buttons do the same in every tool.

use super::{Tool, ToolInfo};
use crate::app::App;
use eframe::egui::{CursorIcon, Key, Painter};

pub static ORBIT: ToolInfo = ToolInfo {
    tr: "Döndür",
    en: "Orbit",
    key: Some(Key::O),
    icon: |i| {
        i.ring(12., 12., 3.);
        let arc: Vec<(f32, f32)> = (0..=20)
            .map(|k| {
                let a = 0.5 + k as f32 / 20.0 * 5.0;
                (12. + 8.5 * a.cos(), 12. + 8.5 * a.sin())
            })
            .collect();
        i.line(&arc);
        i.accent(&[(17., 3.8), (18.2, 7.2), (21.4, 5.4)]);
    },
    make: || {
        Box::new(Navigate((
            "Sürükle: döndür (her araçta orta ya da sağ tuş)",
            "Drag to orbit (middle or right button in any tool)",
        )))
    },
};

pub static PAN: ToolInfo = ToolInfo {
    tr: "Kaydır",
    en: "Pan",
    key: Some(Key::H),
    icon: |i| {
        i.line(&[(4., 12.), (20., 12.)]);
        i.line(&[(8., 8.), (4., 12.), (8., 16.)]);
        i.line(&[(16., 8.), (20., 12.), (16., 16.)]);
    },
    make: || {
        Box::new(Navigate((
            "Sürükle: kaydır (her araçta Shift + orta tuş)",
            "Drag to pan (Shift + middle button in any tool)",
        )))
    },
};

struct Navigate((&'static str, &'static str));

impl Tool for Navigate {
    fn hint(&self) -> (&'static str, &'static str) {
        self.0
    }
    fn overlay(&self, _: &App, _: &Painter, _: &super::Pointer) {}
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Grab
    }
}
