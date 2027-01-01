//! Cut, copy and paste. The clipboard outlives the document, so it works between files.

use super::App;
use super::commands::Command;
use super::grab::{coinciding, model_edges};
use super::selection::Parts;
use super::tools::move_tool::{self, Move};
use crate::doc::Clip;
use crate::render::Item;
use eframe::egui::{Context, Event, Key, Modifiers};
use glam::DAffine3;
use std::sync::Arc;

pub static CUT: Command = Command {
    tr: "Kes",
    en: "Cut",
    keys: &[(Modifiers::COMMAND, Key::X)],
    enabled: |a| !a.sel.is_empty(),
    on: None,
    run: |a, ctx| {
        if a.copy(ctx) {
            a.delete();
        }
    },
};
pub static COPY: Command = Command {
    tr: "Kopyala",
    en: "Copy",
    keys: &[(Modifiers::COMMAND, Key::C)],
    enabled: |a| !a.sel.is_empty(),
    on: None,
    run: |a, ctx| {
        a.copy(ctx);
    },
};
pub static PASTE: Command = Command {
    tr: "Yapıştır",
    en: "Paste",
    keys: &[(Modifiers::COMMAND, Key::V)],
    enabled: |a| a.clip.is_some(),
    on: None,
    run: |a, _| a.paste(),
};
pub static PASTE_IN_PLACE: Command = Command {
    tr: "Yerine Yapıştır",
    en: "Paste In Place",
    keys: &[],
    enabled: |a| a.clip.is_some(),
    on: None,
    run: |a, _| a.paste_in_place(),
};

/// egui reports these three keys as events of their own.
pub fn requested(ctx: &Context) -> Option<&'static Command> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Cut => Some(&CUT),
            Event::Copy => Some(&COPY),
            Event::Paste(_) | Event::PasteImage(_) => Some(&PASTE),
            _ => None,
        })
    })
}

impl App {
    fn copy(&mut self, ctx: &Context) -> bool {
        self.cancel();
        let p = Parts::of(&self.sel);
        if self.sel.is_empty() {
            self.note = self.t("Önce bir şey seç", "Select something first").into();
            return false;
        }
        self.clip = Some(Arc::new(self.doc.copy_with(&p.faces, &p.edges, &p.insts, &p.notes)));
        // Without any text on the system's clipboard, Ctrl+V would not be reported.
        ctx.copy_text("sketch-down".into());
        true
    }
    /// Attaches what was copied to the pointer, by its lowest corner.
    fn paste(&mut self) {
        let Some(clip) = self.clip.clone() else { return };
        let Some((hold, _)) = clip.bounds() else { return };
        let by = clip.in_place(&self.doc);
        let back = DAffine3::from_translation(-by.transform_point3(hold)) * by;
        let ghost = clip.content().flat().iter().flat_map(|(m, xf)| model_edges(m, &(back * *xf))).collect();
        self.start_tool(&move_tool::INFO, Box::new(Move::pasting(clip, hold, ghost)));
    }
    fn paste_in_place(&mut self) {
        self.cancel();
        if let Some(clip) = self.clip.clone() {
            self.paste_at(&clip, &clip.in_place(&self.doc));
        }
    }
    /// Adds a clip under a transform and selects it.
    pub fn paste_at(&mut self, clip: &Clip, by: &DAffine3) {
        let before = self.doc.clone();
        let Some(insts) = self.doc.paste(clip, by) else {
            self.note = self.t("Bir bileşen kendi içine konamaz", "A component cannot contain itself").into();
            return;
        };
        self.sel = insts.into_iter().map(Item::Inst).collect();
        self.sel.extend(coinciding(&self.doc.model, &clip.content().model, by));
        self.commit(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::commands::Entry;

    #[test]
    fn paste_can_be_reached_without_a_shortcut() {
        let edit = &crate::app::commands::MENUS[1].entries;
        assert!(edit.iter().any(|e| matches!(e, Entry::Cmd(c) if std::ptr::eq(*c, &PASTE_IN_PLACE))));
    }
}
