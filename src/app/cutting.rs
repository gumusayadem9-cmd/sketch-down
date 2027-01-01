//! Commands that cut: Intersect Faces, and what there is to say about solids.

use super::App;
use super::commands::{Command, Entry::{Cmd, Tool}, Menu, command};
use super::selection::Parts;
use super::tools::solid;
use crate::doc::{Refusal, With};
use crate::model::solid::Flaw;

pub static INTERSECT: Menu = Menu {
    tr: "Yüzeyleri kesiştir",
    en: "Intersect faces",
    entries: &[Cmd(&WITH_MODEL), Cmd(&WITH_SELECTION), Cmd(&WITH_CONTEXT)],
};

pub static SOLIDS: Menu = Menu {
    tr: "Katı araçları",
    en: "Solid tools",
    entries: &[
        Tool(&solid::SHELL), Tool(&solid::UNION), Tool(&solid::SUBTRACT),
        Tool(&solid::TRIM), Tool(&solid::INTERSECT), Tool(&solid::SPLIT),
    ],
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

    /// Why something cannot be used as a solid, or an operation not be done.
    pub fn refusal(&self, why: &Refusal) -> String {
        let count = |n: usize, tr: &'static str, en: &'static str| format!("{n} {}", self.t(tr, en));
        let text = match why {
            Refusal::Flaw(Flaw::Open(e)) => return count(e.len(), "açık kenarı var, katı değil", "open edges, not a solid"),
            Refusal::Flaw(Flaw::Crowded(e)) => {
                return count(e.len(), "kenarında ikiden çok yüzey birleşiyor, katı değil", "edges with more than two faces, not a solid");
            }
            Refusal::Flaw(Flaw::Crossing(f)) => {
                return count(f.len(), "yüzeyi birbirinin içinden geçiyor, katı değil", "faces run through each other, not a solid");
            }
            Refusal::Flaw(Flaw::Empty) => self.t("Yüzeyi yok, katı değil", "Has no faces, not a solid"),
            Refusal::Flaw(Flaw::Twisted) => self.t("İçi ve dışı ayırt edilemiyor, katı değil", "Inside and outside cannot be told apart, not a solid"),
            Refusal::Nested => self.t("İçinde başka gruplar var, katı değil", "Contains other groups, not a solid"),
            Refusal::Locked => self.t("Kilitli: önce sağ tıkla ve kilidini aç", "Locked: right-click and unlock it first"),
            Refusal::Apart => self.t("Bu katılar birbirinin içine girmiyor", "These solids do not overlap"),
            Refusal::Vanished => self.t("Geriye hiçbir şey kalmıyor", "Nothing would be left"),
            Refusal::Muddled => self.t(
                "Yüzeyler ayırt edilemeyecek kadar yakın; birini biraz kaydırıp yeniden dene",
                "Surfaces are too close to tell apart; move one a little and try again",
            ),
        };
        text.into()
    }
}
