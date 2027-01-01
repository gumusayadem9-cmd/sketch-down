//! Texts: labels that point at something, and text that stays in place on the screen.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::Kind;
use crate::geom::Plane;
use crate::note::{Anchor, Note, What};
use crate::render::Item;
use eframe::egui::{Painter, Pos2};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Metin",
    en: "Text",
    key: None,
    icon: |i| {
        i.line(&[(8., 4.), (20., 4.)]);
        i.line(&[(14., 4.), (14., 15.)]);
        i.accent(&[(12., 15.), (4., 21.)]);
        i.accent(&[(4., 16.5), (4., 21.), (9., 21.)]);
    },
    make: || Box::new(Text::default()),
};

#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// The place a label points at, and what it says.
    At(DVec3, String),
    /// A text on the screen follows the pointer, which is this far from its corner.
    Held(u32, [f32; 2], bool),
}

#[derive(Default)]
struct Text {
    state: State,
}

/// A place in the view as a share of its width and height.
fn share(app: &App, p: Pos2) -> [f32; 2] {
    let v = p - app.rect.min;
    [v.x / app.rect.width().max(1.0), v.y / app.rect.height().max(1.0)].map(|x| x.clamp(0.0, 1.0))
}

/// A label with its text at the pointer, at the depth of what it points at.
fn label(app: &App, at: DVec3, text: &str, e: &Pointer) -> What {
    let f = app.frame();
    let plane = Plane::new(at, f.local_normal(app.camera.forward()));
    let off = app.on_plane(e.pos, &plane).map_or(DVec3::ZERO, |p| p - at);
    What::Label { at: Anchor::free(at), off, text: text.to_owned(), leader: true }
}

impl Text {
    /// Adds a text and lets its wording be typed.
    fn add(app: &mut App, what: What) {
        let i = app.put_note(Note::new(what));
        app.write(i, true);
    }
}

impl Tool for Text {
    fn hint(&self) -> (&'static str, &'static str) {
        match self.state {
            State::Idle => (
                "Bir şeyi tıkla: oklu metin · Çift tıkla: oksuz · Boşluğu tıkla: ekrana yaz · Var olanı tıkla: düzenle",
                "Click something: text with an arrow · Double-click: without · Empty space: text on the screen · Existing text: edit",
            ),
            State::At(..) => ("Metnin yerini tıkla", "Click where the text goes"),
            State::Held(..) => ("Metni sürükle", "Drag the text"),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let State::At(at, text) = std::mem::take(&mut self.state) {
            let what = label(app, at, &text, e);
            Self::add(app, what);
            return;
        }
        if let Some(Item::Note(i)) = app.sign_at(e.pos)
            && let Some(n) = app.doc.notes.get(i as usize)
            && n.text().is_some()
            && (!e.snap.kind.point() || matches!(n.what, What::Screen { .. }))
        {
            if let What::Screen { at, .. } = n.what {
                let p = share(app, e.pos);
                self.state = State::Held(i, [p[0] - at[0], p[1] - at[1]], false);
            } else {
                app.write(i, false);
            }
            return;
        }
        if e.snap.kind == Kind::Free {
            let text = app.t("Metin", "Text").to_owned();
            Self::add(app, What::Screen { at: share(app, e.pos), text });
        } else {
            self.state = State::At(e.snap.p, app.describe(&e.snap));
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        if let State::Held(i, by, far) = self.state {
            let p = share(app, e.pos);
            let to = [p[0] - by[0], p[1] - by[1]].map(|x| x.clamp(0.0, 1.0));
            let now = app.doc.notes.get(i as usize).map(|n| &n.what);
            if !matches!(now, Some(What::Screen { at, .. }) if *at != to && (far || (at[0] - to[0]).hypot(at[1] - to[1]) > 0.005)) {
                return;
            }
            let set = |d: &mut crate::doc::Doc| {
                if let What::Screen { at, .. } = &mut d.notes[i as usize].what {
                    *at = to;
                }
            };
            // The first movement is the step to undo, the rest belongs to it.
            if far {
                set(&mut app.doc);
                app.touch();
            } else {
                app.edit_doc(set);
                self.state = State::Held(i, by, true);
            }
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        match &self.state {
            State::Held(i, _, far) => {
                let (i, far) = (*i, *far);
                self.state = State::Idle;
                if !far {
                    app.write(i, false);
                }
            }
            State::At(..) if e.dragged => self.press(app, e),
            _ if e.clicks == 2 && !e.dragged && e.snap.kind != Kind::Free => {
                // The first of the two clicks began a label and the second put it down.
                self.state = State::Idle;
                let what = app.writing_note().map(|n| n.what.clone());
                if let Some(What::Label { at, text, .. }) = what {
                    app.leave_writing();
                    app.step(true);
                    app.redo.clear();
                    Self::add(app, What::Label { at: Anchor::free(at.p), off: DVec3::ZERO, text, leader: false });
                }
            }
            _ => {}
        }
    }
    fn cancel(&mut self, _: &mut App) {
        self.state = State::Idle;
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Idle => {
                if e.snap.kind != Kind::Free {
                    app.mark_snap(p, e);
                }
            }
            State::At(at, text) => app.preview_note(p, Note::new(label(app, *at, text, e))),
            State::Held(..) => {}
        }
    }
}
