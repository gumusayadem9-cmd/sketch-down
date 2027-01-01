//! 3D text: a dialog asks for it, and a click puts it down, standing out from a face.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::grab::model_edges;
use crate::model::Model;
use crate::render::Item;
use eframe::egui::Painter;
use glam::{DAffine3, DMat3, DVec3};
use std::collections::HashSet;

pub static INFO: ToolInfo = ToolInfo {
    tr: "3B metin",
    en: "3D text",
    key: None,
    icon: |i| {
        i.fill(&[(4., 20.), (10., 6.), (13., 6.), (19., 20.), (16., 20.), (14.5, 16.), (8.5, 16.), (7., 20.)]);
        i.accent(&[(10., 6.), (13., 3.), (16., 3.), (22., 17.), (19., 20.)]);
    },
    make: || Box::new(Letters::default()),
};

#[derive(Default)]
pub struct Letters {
    held: Option<Held>,
}

struct Held {
    name: String,
    model: Model,
    ghost: Vec<(DVec3, DVec3)>,
}

impl Letters {
    /// Ready to put down this body, which is made in world units.
    pub fn holding(name: String, model: Model) -> Self {
        let ghost = model_edges(&model, &DAffine3::IDENTITY);
        Self { held: Some(Held { name, model, ghost }) }
    }
}

/// Upright and facing the eye on the face under the pointer, else along red and green.
fn placed(app: &App, e: &Pointer) -> DAffine3 {
    let f = app.frame();
    let m = f.guides().matrix3;
    let ray = app.ray(e.pos);
    let n = e.snap.n.map(|n| f.normal(n)).map_or(m.z_axis, |n| if n.dot(ray.d) > 0.0 { -n } else { n });
    let u = if n.dot(m.z_axis).abs() > 1.0 - 1e-9 { m.x_axis } else { m.z_axis.cross(n).normalize() };
    let world = DAffine3 { matrix3: DMat3::from_cols(u, n.cross(u), n), translation: f.world(e.snap.p) };
    app.doc.xf().inverse() * world
}

impl Tool for Letters {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.held.is_some() {
            ("Metnin yerini tıkla · Esc: vazgeç", "Click where to put the text · Esc: cancel")
        } else {
            ("Tıkla: yeni metin yaz", "Click to write a new text")
        }
    }
    fn chosen(&mut self, app: &mut App) {
        app.lettering.open();
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let Some(h) = self.held.take() else {
            app.lettering.open();
            return;
        };
        let xf = placed(app, e);
        let i = app.edit_doc(|d| d.add_component(&h.name, h.model, xf));
        app.sel = HashSet::from([Item::Inst(i as u32)]);
    }
    fn release(&mut self, _: &mut App, _: &Pointer) {}
    fn cancel(&mut self, _: &mut App) {
        self.held = None;
    }
    fn busy(&self) -> bool {
        self.held.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        if let Some(h) = &self.held {
            app.draw_ghost(p, &h.ghost, &placed(app, e));
            app.mark_snap(p, e);
        }
    }
}
