//! Moving and copying; also puts down new component instances.

use super::{Pointer, Tool, ToolInfo};
use crate::app::grab::Grab;
use crate::app::snap::{AXIS_COLORS, Kind, Snapping};
use crate::app::{App, PREVIEW};
use crate::doc::Inst;
use crate::render::Item;
use eframe::egui::{Key, Painter, Stroke};
use glam::{DAffine3, DVec3};
use std::collections::HashSet;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Taşı",
    en: "Move",
    key: Some(Key::M),
    icon: |i| {
        i.line(&[(12., 3.), (12., 21.)]);
        i.line(&[(3., 12.), (21., 12.)]);
        i.accent(&[(9.5, 5.5), (12., 3.), (14.5, 5.5)]);
        i.accent(&[(9.5, 18.5), (12., 21.), (14.5, 18.5)]);
        i.accent(&[(5.5, 9.5), (3., 12.), (5.5, 14.5)]);
        i.accent(&[(18.5, 9.5), (21., 12.), (18.5, 14.5)]);
    },
    make: || Box::new(Move::default()),
};

#[derive(Default)]
pub struct Move {
    state: State,
    /// What was moved last and by how much, for retyping the distance.
    last: Option<(Box<Grab>, DVec3)>,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Drag {
        from: DVec3,
        grab: Box<Grab>,
    },
    /// A component instance waiting to be put down.
    Place {
        def: usize,
        /// Its edges relative to its origin.
        ghost: Vec<(DVec3, DVec3)>,
    },
}

impl Move {
    pub fn placing(def: usize, ghost: Vec<(DVec3, DVec3)>) -> Self {
        Self { state: State::Place { def, ghost }, last: None }
    }
    fn finish(&mut self, app: &mut App, mut grab: Box<Grab>) {
        let d = grab.xf().translation;
        self.last = grab.finish(app).then_some((grab, d));
    }
}

impl Tool for Move {
    fn hint(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle => (
                "Seçimi, köşeyi, kenarı ya da yüzeyi tutup taşı",
                "Grab the selection, a corner, an edge or a face",
            ),
            State::Drag { .. } => (
                "Hedefi tıkla ya da mesafe yaz + Enter · Ctrl: kopyala · Ok tuşları: eksene kilitle",
                "Click the target or type a distance + Enter · Ctrl: copy · Arrows: lock axis",
            ),
            State::Place { .. } => {
                ("Yerleştirilecek noktayı tıkla · Esc: vazgeç", "Click where to put it · Esc: cancel")
            }
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match std::mem::take(&mut self.state) {
            State::Idle => {
                if let Some(grab) = Grab::under(app, e) {
                    self.state = State::Drag { from: e.snap.p, grab: Box::new(grab) };
                }
            }
            State::Drag { grab, .. } => self.finish(app, grab),
            State::Place { def, .. } => {
                if app.doc.can_place(def) {
                    app.edit_doc(|d| d.insts.push(Inst { def, xf: DAffine3::from_translation(e.snap.p) }));
                    app.sel = HashSet::from([Item::Inst(app.doc.insts.len() as u32 - 1)]);
                }
            }
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let State::Drag { from, grab } = &mut self.state {
            grab.set(app, DAffine3::from_translation(e.snap.p - *from));
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let State::Drag { grab, .. } = &mut self.state else { return false };
        let Some(d) = app.unit.parse(text).and_then(|l| app.frame().along(grab.xf().translation, l)) else {
            return false;
        };
        grab.set(app, DAffine3::from_translation(d));
        if let State::Drag { grab, .. } = std::mem::take(&mut self.state) {
            self.finish(app, grab);
        }
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((grab, d)) = &mut self.last else { return false };
        let Some(by) = app.unit.parse(text).and_then(|l| app.frame().along(*d, l)) else { return false };
        let done = grab.again(app, DAffine3::from_translation(by));
        if done {
            *d = by;
        }
        done
    }
    fn ctrl(&mut self, app: &mut App) {
        if let State::Drag { grab, .. } = &mut self.state {
            grab.toggle_copy(app);
        }
    }
    fn cancel(&mut self, app: &mut App) {
        if let State::Drag { mut grab, .. } = std::mem::take(&mut self.state) {
            grab.abandon(app);
        }
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn snapping(&self) -> Snapping<'_> {
        match &self.state {
            State::Drag { from, grab } => Snapping { anchor: Some(*from), axes: true, held: Some(grab) },
            _ => Snapping::default(),
        }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Drag { from, grab } => {
                let d = grab.xf().translation;
                let c = if let Kind::Axis(i) = e.snap.kind { AXIS_COLORS[i] } else { PREVIEW };
                app.seg(p, *from, *from + d, Stroke::new(1.5, c));
                grab.draw_ghost(app, p);
                let plus = if grab.copying() { "+ " } else { "" };
                app.tip(p, e, &format!("{plus}{}", app.unit.fmt(app.frame().len(d))));
            }
            State::Place { def, ghost } => {
                app.draw_ghost(p, ghost, &DAffine3::from_translation(e.snap.p));
                app.tip(p, e, app.doc.name(*def));
            }
            State::Idle if app.sel.is_empty() && e.snap.kind != Kind::End => {
                app.item_at(e.pos).into_iter().for_each(|i| app.tint_item(p, i));
                return;
            }
            State::Idle => {}
        }
        app.mark_snap(p, e);
    }
}
