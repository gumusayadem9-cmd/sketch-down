//! Orbit, pan, zoom and look around. Dragging itself is handled by `App::navigate`,
//! because the middle and right buttons do the same in every tool.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::camera::parse_fov;
use eframe::egui::{Color32, CursorIcon, Key, Painter, Pos2, Rect, Stroke, StrokeKind};

pub static ORBIT: ToolInfo = ToolInfo {
    tr: "Yörünge",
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
            "Sürükle: çevresinde dön (her araçta orta tuş)",
            "Drag to orbit (middle button in any tool)",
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

pub static ZOOM: ToolInfo = ToolInfo {
    tr: "Yakınlaştır",
    en: "Zoom",
    key: Some(Key::Z),
    icon: |i| {
        i.disc(10., 10., 6.);
        i.line(&[(14.5, 14.5), (20.5, 20.5)]);
        i.accent(&[(7.5, 10.), (12.5, 10.)]);
        i.accent(&[(10., 7.5), (10., 12.5)]);
    },
    make: || Box::new(Zoom),
};

pub static ZOOM_WINDOW: ToolInfo = ToolInfo {
    tr: "Pencereye yakınlaş",
    en: "Zoom window",
    key: None,
    icon: |i| {
        for c in [[(3., 7.), (3., 3.), (7., 3.)], [(17., 3.), (21., 3.), (21., 7.)], [(3., 13.), (3., 17.), (7., 17.)]] {
            i.accent(&c);
        }
        i.disc(12., 10., 4.5);
        i.line(&[(15.4, 13.4), (21., 19.)]);
    },
    make: || Box::new(ZoomWindow::default()),
};

pub static LOOK: ToolInfo = ToolInfo {
    tr: "Etrafa bak",
    en: "Look around",
    key: None,
    icon: |i| {
        let lid = |up: f32| -> Vec<(f32, f32)> {
            (0..=16)
                .map(|k| {
                    let x = k as f32 / 8.0 - 1.0;
                    (12. + 9.5 * x, 12. + up * 6. * (1. - x * x))
                })
                .collect()
        };
        i.line(&lid(-1.));
        i.line(&lid(1.));
        i.dot(12., 12., 3.);
    },
    make: || Box::new(Look),
};

struct Navigate((&'static str, &'static str));

impl Tool for Navigate {
    fn hint(&self) -> (&'static str, &'static str) {
        self.0
    }
    fn overlay(&self, _: &App, _: &Painter, _: &Pointer) {}
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Grab
    }
}

struct Zoom;

impl Tool for Zoom {
    fn hint(&self) -> (&'static str, &'static str) {
        (
            "Yukarı/aşağı sürükle: yakınlaş/uzaklaş · Shift: görüş açısı · Yaz: 35 ya da 50mm",
            "Drag up/down to zoom · Shift: field of view · Type 35 or 50mm",
        )
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let fov = parse_fov(text);
        if let Some(f) = fov {
            app.remember_view();
            app.camera.fov = f;
        }
        fov.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if !app.camera.parallel() {
            app.measured(p, e, &format!("{}: {:.1}°", app.t("Görüş açısı", "Field of view"), app.camera.fov));
        }
    }
    fn cursor(&self) -> CursorIcon {
        CursorIcon::ZoomIn
    }
}

#[derive(Default)]
struct ZoomWindow {
    from: Option<Pos2>,
}

impl Tool for ZoomWindow {
    fn hint(&self) -> (&'static str, &'static str) {
        ("Yakınlaşılacak alanın çevresine kutu çiz", "Drag a box around what should fill the view")
    }
    fn press(&mut self, _: &mut App, e: &Pointer) {
        self.from = Some(e.pos);
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if let Some(from) = self.from.take()
            && e.dragged
        {
            app.zoom_window(Rect::from_two_pos(from, e.pos));
        }
    }
    fn cancel(&mut self, _: &mut App) {
        self.from = None;
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Görüş açısı", "Field of view")
    }
    fn busy(&self) -> bool {
        self.from.is_some()
    }
    fn overlay(&self, _: &App, p: &Painter, e: &Pointer) {
        if let Some(from) = self.from {
            let s = Stroke::new(1.0, Color32::from_rgb(60, 66, 78));
            p.rect(Rect::from_two_pos(from, e.pos), 0.0, s.color.gamma_multiply(0.08), s, StrokeKind::Middle);
        }
    }
}

struct Look;

impl Tool for Look {
    fn hint(&self) -> (&'static str, &'static str) {
        ("Sürükle: olduğun yerde etrafa bak · Yaz: göz yüksekliği", "Drag to look around from where you are · Type an eye height")
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        super::walk::type_eye_height(app, text)
    }
    fn overlay(&self, _: &App, _: &Painter, _: &Pointer) {}
    fn cursor(&self) -> CursorIcon {
        CursorIcon::AllScroll
    }
}
