//! The solid tools: combining closed groups by clicking them one after the other.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Parts;
use crate::doc::{Refusal, SolidOp};
use crate::icons::Icon;
use crate::render::Item;
use eframe::egui::{Color32, Painter, vec2};
use std::collections::HashSet;

macro_rules! tool {
    ($name:ident, $tr:literal, $en:literal, $op:ident, $icon:expr) => {
        pub static $name: ToolInfo = ToolInfo {
            tr: $tr,
            en: $en,
            key: None,
            icon: $icon,
            make: || Box::new(Solids { op: SolidOp::$op, first: None, seen: None }),
        };
    };
}

/// The first of the two overlapping squares all the icons are made of.
const A: [(f32, f32); 4] = [(3., 3.), (15., 3.), (15., 15.), (3., 15.)];
/// Where they overlap, and what each has on its own.
const AB: [(f32, f32); 4] = [(9., 9.), (15., 9.), (15., 15.), (9., 15.)];
const A_ONLY: [(f32, f32); 7] = [(3., 3.), (15., 3.), (15., 9.), (9., 9.), (9., 15.), (3., 15.), (3., 3.)];
const B_ONLY: [(f32, f32); 7] = [(15., 9.), (21., 9.), (21., 21.), (9., 21.), (9., 15.), (15., 15.), (15., 9.)];
const BOTH: [(f32, f32); 9] =
    [(3., 3.), (15., 3.), (15., 9.), (21., 9.), (21., 21.), (9., 21.), (9., 15.), (3., 15.), (3., 3.)];

fn shift<const N: usize>(p: [(f32, f32); N], d: f32) -> [(f32, f32); N] {
    p.map(|(x, y)| (x + d, y + d))
}

tool!(SHELL, "Dış kabuk", "Outer shell", Shell, |i: &Icon| {
    i.accent(&BOTH);
    i.fill(&AB);
});
tool!(UNION, "Birleştir", "Union", Union, |i: &Icon| {
    i.accent(&BOTH);
});
tool!(SUBTRACT, "Çıkar", "Subtract", Subtract, |i: &Icon| {
    i.line(&[A[3], A[0], A[1]]);
    i.accent(&B_ONLY);
});
tool!(TRIM, "Kırp", "Trim", Trim, |i: &Icon| {
    i.fill(&A);
    i.accent(&B_ONLY);
});
tool!(INTERSECT, "Kesişim", "Intersect", Intersect, |i: &Icon| {
    i.line(&A_ONLY);
    i.line(&B_ONLY);
    i.accent(&[AB[0], AB[1], AB[2], AB[3], AB[0]]);
});
tool!(SPLIT, "Parçala", "Split", Split, |i: &Icon| {
    i.line(&shift(A_ONLY, -2.));
    i.line(&shift(B_ONLY, 2.));
    i.accent(&[AB[0], AB[1], AB[2], AB[3], AB[0]]);
});

struct Solids {
    op: SolidOp,
    /// The instance clicked first, or what has been made of it so far.
    first: Option<u32>,
    /// What is under the pointer, when that was looked at, and why it cannot be used.
    seen: Option<(u32, u64, Option<Refusal>)>,
}

impl Solids {
    fn look(&mut self, app: &App, e: &Pointer) {
        let Some(Item::Inst(i)) = app.surface_at(e.pos) else {
            self.seen = None;
            return;
        };
        if self.seen.as_ref().is_none_or(|s| (s.0, s.1) != (i, app.rev)) {
            self.seen = Some((i, app.rev, app.doc.solid_refusal(i as usize)));
        }
    }
    fn run(&mut self, app: &mut App, which: &[u32]) {
        let which: Vec<usize> = which.iter().map(|&i| i as usize).collect();
        let stem = match self.op {
            SolidOp::Shell => app.t("Dış kabuk", "Outer shell"),
            SolidOp::Union => app.t("Birleşim", "Union"),
            SolidOp::Subtract | SolidOp::Trim => app.t("Fark", "Difference"),
            SolidOp::Intersect => app.t("Kesişim", "Intersection"),
            SolidOp::Split => app.t("Parça", "Piece"),
        };
        let before = app.doc.clone();
        match app.doc.solid_op(self.op, &which, stem) {
            Ok(new) if !new.is_empty() => {
                // The first stays where nothing came before it in the list but what is gone.
                self.first = match self.op {
                    SolidOp::Shell | SolidOp::Union | SolidOp::Intersect => Some(new[0] as u32),
                    SolidOp::Trim => Some((which[0] - (which[1] < which[0]) as usize) as u32),
                    _ => None,
                };
                app.commit(before);
                let open = new.iter().any(|&i| app.doc.solid_refusal(i).is_some());
                app.sel = new.into_iter().map(|i| Item::Inst(i as u32)).collect();
                if open {
                    let text = app.t(
                        "Sonuç kendine yalnızca bir kenarda değiyor; artık katı sayılmaz",
                        "The result touches itself along an edge only and no longer counts as a solid",
                    );
                    app.note = text.into();
                }
            }
            Ok(_) => {}
            Err((who, why)) => {
                app.note = app.refusal(&why);
                app.sel = who.map(|i| Item::Inst(i as u32)).into_iter().collect();
                app.stale = true;
            }
        }
        self.seen = None;
    }
}

impl Tool for Solids {
    fn hint(&self) -> (&'static str, &'static str) {
        match (self.op, self.first.is_some()) {
            (SolidOp::Subtract, false) => ("Kesecek katı grubu tıkla; sonra kesileni", "Click the solid that cuts, then the one to be cut"),
            (SolidOp::Subtract, true) => ("Kesilecek katıyı tıkla; ilki yok olur", "Click the solid to cut; the first one disappears"),
            (SolidOp::Trim, false) => ("Kesecek katı grubu tıkla; yerinde kalır", "Click the solid that cuts; it will stay"),
            (SolidOp::Trim, true) => ("Kesilecek katıları tıkla · Esc: bitir", "Click the solids to cut · Esc: done"),
            (SolidOp::Shell | SolidOp::Union | SolidOp::Intersect, true) => {
                ("Eklenecek katıyı tıkla, istersen başkalarını da · Esc: bitir", "Click the solid to combine it with, then more if you like · Esc: done")
            }
            (_, true) => ("İkinci katıyı tıkla", "Click the second solid"),
            (_, false) => ("Birinci katı grubu ya da bileşeni tıkla", "Click the first solid group or component"),
        }
    }
    fn chosen(&mut self, app: &mut App) {
        let mut which: Vec<u32> = Parts::of(&app.sel).insts.into_iter().collect();
        which.sort_unstable();
        match which[..] {
            [] => {}
            [one] => {
                if let Some(why) = app.doc.solid_refusal(one as usize) {
                    app.note = app.refusal(&why);
                } else {
                    self.first = Some(one);
                }
            }
            // Which one cuts has to be said by clicking.
            _ if matches!(self.op, SolidOp::Subtract | SolidOp::Trim) => {}
            _ if self.op == SolidOp::Split && which.len() > 2 => {
                app.note = app.t("Parçala iki katıyla çalışır", "Split works on two solids").into();
            }
            _ => self.run(app, &which),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        self.look(app, e);
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        self.look(app, e);
        let Some((i, _, refusal)) = self.seen.clone() else {
            if app.surface_at(e.pos).is_some() {
                app.note = app.t("Önce bunu grup yap (Ctrl+G)", "Make this a group first (Ctrl+G)").into();
            }
            return;
        };
        if let Some(why) = refusal {
            app.note = app.refusal(&why);
            return;
        }
        match self.first {
            None => self.first = Some(i),
            // On its own, a solid can still lose its voids.
            Some(f) if f == i && self.op == SolidOp::Shell => self.run(app, &[f]),
            Some(f) if f == i => {}
            Some(f) => self.run(app, &[f, i]),
        }
    }
    fn cancel(&mut self, _app: &mut App) {
        self.first = None;
        self.seen = None;
    }
    fn busy(&self) -> bool {
        self.first.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let Some((i, _, refusal)) = &self.seen else { return };
        let (colour, text) = match refusal {
            Some(why) => (Color32::from_rgba_unmultiplied(220, 50, 40, 60), app.refusal(why)),
            None if self.first.is_some_and(|f| f != *i) => (Color32::from_rgba_unmultiplied(40, 120, 255, 45), "2".into()),
            None => (Color32::from_rgba_unmultiplied(40, 120, 255, 45), "1".into()),
        };
        app.tint_all(p, &HashSet::from([Item::Inst(*i)]), colour);
        app.tint_item(p, Item::Inst(*i));
        app.label(p, e.pos + vec2(14.0, 10.0), &text);
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if let Some(f) = self.first {
            app.tint_all(p, &HashSet::from([Item::Inst(f)]), Color32::from_rgba_unmultiplied(255, 150, 0, 50));
        }
    }
}
