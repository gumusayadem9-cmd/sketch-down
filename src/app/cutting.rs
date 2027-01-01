//! Commands that cut: Intersect Faces.

use super::App;
use super::commands::{Command, Entry::Cmd, Menu, command};
use super::selection::Parts;
use crate::doc::With;

pub static INTERSECT: Menu = Menu {
    tr: "Yüzeyleri kesiştir",
    en: "Intersect faces",
    entries: &[Cmd(&WITH_MODEL), Cmd(&WITH_SELECTION), Cmd(&WITH_CONTEXT)],
};

fn surfaces(app: &App) -> bool {
    let p = Parts::of(&app.sel);
    !p.faces.is_empty() || !p.insts.is_empty()
}

command!(WITH_MODEL, "Modelle", "With model", &[], surfaces, |a, _| a.intersect(With::Model));
command!(WITH_SELECTION, "Seçimle", "With selection", &[], surfaces, |a, _| a.intersect(With::Selection));
command!(WITH_CONTEXT, "Bu grubun içiyle", "With context", &[], surfaces, |a, _| a.intersect(With::Context));

impl App {
    pub fn intersect(&mut self, with: With) {
        self.cancel();
        let p = Parts::of(&self.sel);
        let before = self.doc.clone();
        let new = self.doc.intersect(&p.faces, &p.insts, with);
        if new.is_empty() {
            self.doc = before;
            self.note = self.t("Kesişen bir şey yok", "Nothing intersects").into();
            return;
        }
        self.commit(before);
        self.note = format!("{} {}", new.len(), self.t("yeni kenar", "new edges"));
    }
}
