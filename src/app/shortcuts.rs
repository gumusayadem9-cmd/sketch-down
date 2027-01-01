//! Which keys do what: what tools and commands come with, and what the user made of it.

use super::App;
use super::commands::{self, Command, Entry, Menu};
use super::tools::{TOOLS, ToolInfo};
use eframe::egui::{Context, Event, Key, Modifiers};
use std::collections::BTreeMap;
use std::ptr;

/// A key with what is held along with it: only `command`, `shift` and `alt` are set.
pub type Stroke = (Modifiers, Key);

#[derive(Clone, Copy)]
pub enum Action {
    Tool(&'static ToolInfo),
    Cmd(&'static Command),
}

pub struct Bound {
    pub action: Action,
    /// The menus it is in, outermost first; empty for tools.
    pub under: Vec<&'static Menu>,
    pub strokes: Vec<Stroke>,
}

/// What the user changed, as it is stored: the keys by the name of what they do.
pub type Changes = BTreeMap<String, Vec<String>>;

pub struct Keymap(pub Vec<Bound>);

impl Action {
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Tool(t) => (t.tr, t.en),
            Self::Cmd(c) => (c.tr, c.en),
        }
    }
    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Tool(a), Self::Tool(b)) => ptr::eq(a, b),
            (Self::Cmd(a), Self::Cmd(b)) => ptr::eq(a, b),
            _ => false,
        }
    }
    fn defaults(self) -> Vec<Stroke> {
        match self {
            Self::Tool(t) => t.key.map(|k| (Modifiers::NONE, k)).into_iter().collect(),
            Self::Cmd(c) => c.keys.to_vec(),
        }
    }
}

impl Bound {
    /// Names are only unique within a menu.
    fn id(&self) -> String {
        format!("{}/{}", self.under.last().map_or("Tool", |m| m.en), self.action.names().1)
    }
    pub fn changed(&self) -> bool {
        self.strokes != self.action.defaults()
    }
}

/// Letters and the space bar arrive as text, so that they do not interfere with typing a measurement.
pub fn is_text((m, k): Stroke) -> bool {
    m.is_none() && (k == Key::Space || k.name().len() == 1)
}
/// Whether a letter that arrived as text belongs to the key.
pub fn types(k: Key, c: char) -> bool {
    // On Turkish keyboards the key for I types a letter that only they have.
    let c = if c == 'ı' { 'i' } else { c };
    k == Key::Space && c == ' ' || k.name().eq_ignore_ascii_case(c.encode_utf8(&mut [0; 4]))
}

/// "Ctrl+Shift+G", with the names that are stored.
fn write((m, k): Stroke) -> String {
    let held = [(m.command, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")];
    held.iter().filter(|h| h.0).map(|h| h.1).chain([k.name()]).collect()
}
fn read(s: &str) -> Option<Stroke> {
    let (held, key) = s.rsplit_once('+').unwrap_or(("", s));
    let m = held.split('+').filter(|h| !h.is_empty()).try_fold(Modifiers::NONE, |m, h| match h {
        "Ctrl" => Some(m | Modifiers::COMMAND),
        "Alt" => Some(m | Modifiers::ALT),
        "Shift" => Some(m | Modifiers::SHIFT),
        _ => None,
    })?;
    Some((m, Key::from_name(key)?)).filter(|s| refusal(*s).is_none())
}

/// Cut, copy and paste come from the system, whatever is chosen here.
pub fn fixed((m, k): Stroke) -> bool {
    m == Modifiers::COMMAND && matches!(k, Key::C | Key::X | Key::V)
}
/// Why a key cannot be given to something.
pub fn refusal(s: Stroke) -> Option<(&'static str, &'static str)> {
    let (m, k) = s;
    let sizes = matches!(k, Key::Plus | Key::Minus | Key::Equals | Key::Num0);
    let plain = !m.command && !m.alt;
    let named = matches!(k, Key::Insert | Key::Delete | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Space);
    let letter = k.name().len() == 1 && !k.name().starts_with(|c: char| c.is_ascii_digit());
    let function = k.name().len() > 1 && k.name().starts_with('F') && k.name()[1..].parse::<u32>().is_ok();
    if fixed(s) {
        Some(("Kes, kopyala ve yapıştır bu tuşlarda kalır", "Cut, copy and paste keep these keys"))
    } else if matches!(k, Key::Escape | Key::Enter | Key::Backspace | Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight) {
        Some(("Bu tuşun çizerken başka bir işi var", "This key has another use while drawing"))
    } else if m.command && sizes {
        Some(("Bu tuşlar kenar sayısını ve arayüzün boyutunu değiştirir", "These keys change the number of segments and the size of the interface"))
    } else if plain && !(named || letter || function) {
        Some(("Rakam ve işaretler ölçü yazmak içindir: Ctrl ya da Alt ile birlikte kullan", "Digits and signs are for measurements: use them with Ctrl or Alt"))
    } else {
        None
    }
}

/// The key pressed in this frame.
pub fn pressed(ctx: &Context) -> Option<Stroke> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key { key, pressed: true, repeat: false, modifiers: m, .. } if !super::input::is_modifier(*key) => {
                Some((Modifiers { alt: m.alt, shift: m.shift, command: m.command, ..Modifiers::NONE }, *key))
            }
            // These never arrive as keys.
            Event::Copy => Some((Modifiers::COMMAND, Key::C)),
            Event::Cut => Some((Modifiers::COMMAND, Key::X)),
            Event::Paste(_) => Some((Modifiers::COMMAND, Key::V)),
            _ => None,
        })
    })
}

impl Keymap {
    pub fn new(changes: &Changes) -> Self {
        let tools = TOOLS.iter().copied().flatten().map(|t| (Action::Tool(t), vec![]));
        let mut all: Vec<Bound> = vec![];
        let (mut own, mut theirs) = (vec![], vec![]);
        for (action, under) in tools.chain(commands()) {
            if all.iter().any(|b| b.action.is(action)) {
                continue;
            }
            let mut b = Bound { action, under, strokes: action.defaults() };
            let change = changes.get(&b.id());
            if let Some(c) = change {
                b.strokes.retain(|s| fixed(*s));
                b.strokes.extend(c.iter().filter_map(|s| read(s)));
            }
            if change.is_some() { own.push(b.strokes.clone()) } else { theirs.push(all.len()) }
            all.push(b);
        }
        // What was chosen counts more than what something comes with, maybe only since then.
        let own = own.concat();
        theirs.into_iter().for_each(|i| all[i].strokes.retain(|s| !own.contains(s)));
        Self(all)
    }
    pub fn changes(&self) -> Changes {
        let list = |b: &Bound| b.strokes.iter().filter(|s| !fixed(**s)).map(|s| write(*s)).collect();
        self.0.iter().filter(|b| b.changed()).map(|b| (b.id(), list(b))).collect()
    }
    /// What a key does.
    pub fn at(&self, s: Stroke) -> Option<usize> {
        self.0.iter().position(|b| b.strokes.contains(&s))
    }
    /// Gives a key to an action, and takes it from any other.
    pub fn give(&mut self, i: usize, s: Stroke) {
        self.0.iter_mut().for_each(|b| b.strokes.retain(|x| *x != s));
        self.0[i].strokes.push(s);
    }
    /// The keys an action comes with, which others lose.
    pub fn reset(&mut self, i: usize) {
        self.0[i].strokes.clear();
        self.0[i].action.defaults().into_iter().for_each(|s| self.give(i, s));
    }
    fn of(&self, a: Action) -> Option<Stroke> {
        self.0.iter().find(|b| b.action.is(a))?.strokes.first().copied()
    }
}

/// Commands with the menus they are in.
fn commands() -> impl Iterator<Item = (Action, Vec<&'static Menu>)> {
    fn within(m: &'static Menu, mut under: Vec<&'static Menu>, out: &mut Vec<(Action, Vec<&'static Menu>)>) {
        under.push(m);
        for e in m.entries {
            match e {
                Entry::Cmd(c) => out.push((Action::Cmd(c), under.clone())),
                Entry::Sub(m) => within(m, under.clone(), out),
                Entry::Tool(_) | Entry::Line | Entry::Custom(_) => {}
            }
        }
    }
    let mut out = vec![];
    commands::MENUS.iter().chain([&commands::ELSEWHERE]).for_each(|m| within(m, vec![], &mut out));
    out.into_iter()
}

impl App {
    /// "Ctrl+Shift+G", in the chosen language.
    pub fn stroke_name(&self, s: Stroke) -> String {
        let name = write(s);
        let (held, _) = name.rsplit_once('+').unwrap_or_default();
        let key = match s.1 {
            Key::Space => self.t("Boşluk", "Space"),
            Key::Delete => "Del",
            Key::PageUp => "Page Up",
            Key::PageDown => "Page Down",
            k => k.name(),
        };
        if held.is_empty() { key.into() } else { format!("{held}+{key}") }
    }
    /// The first key of a tool or command, empty without one.
    pub fn key_of(&self, a: Action) -> String {
        self.keymap.of(a).map_or(String::new(), |s| self.stroke_name(s))
    }
    /// Does what a key is for, without checking whether that is possible for what has one from
    /// the start: those say why nothing happened.
    pub fn act(&mut self, i: usize, ctx: &Context) {
        match self.keymap.0[i].action {
            Action::Tool(t) => self.set_tool(t),
            Action::Cmd(c) if !c.keys.is_empty() || (c.enabled)(self) => (c.run)(self, ctx),
            Action::Cmd(_) => {}
        }
    }
    /// Keeps the keys as they are now for the next time.
    pub fn keep_keys(&mut self) {
        self.settings.keys = self.keymap.changes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(k: &Keymap, en: &str) -> usize {
        k.0.iter().position(|b| b.action.names().1 == en).unwrap()
    }

    #[test]
    fn everything_has_a_name_of_its_own() {
        let k = Keymap::new(&Changes::new());
        let mut ids: Vec<String> = k.0.iter().map(Bound::id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        // And no key does two things.
        let all: Vec<Stroke> = k.0.iter().flat_map(|b| b.strokes.clone()).collect();
        assert!(all.iter().enumerate().all(|(i, s)| !all[..i].contains(s)));
        assert!(all.iter().all(|s| fixed(*s) || refusal(*s).is_none() && read(&write(*s)) == Some(*s)));
        // The solid tools can have one.
        assert!(k.0[find(&k, "Union")].strokes.is_empty());
        assert!(k.changes().is_empty());
    }

    #[test]
    fn changes_are_kept() {
        let mut k = Keymap::new(&Changes::new());
        let (line, union, undo, redo) = (find(&k, "Line"), find(&k, "Union"), find(&k, "Undo"), find(&k, "Redo"));
        let l = (Modifiers::NONE, Key::L);
        assert_eq!(k.at(l), Some(line));
        k.give(union, l);
        k.give(undo, (Modifiers::COMMAND | Modifiers::ALT, Key::F5));
        k.0[redo].strokes.clear();
        assert_eq!((k.at(l), k.0[line].strokes.len()), (Some(union), 0));
        let c = k.changes();
        assert_eq!(c.len(), 4);
        assert_eq!(c["Edit/Undo"], ["Ctrl+Z", "Ctrl+Alt+F5"]);
        let again = Keymap::new(&c);
        assert!(again.0.iter().zip(&k.0).all(|(a, b)| a.strokes == b.strokes));
        // Back to how it was, one by one.
        for i in [line, undo, redo] {
            k.reset(i);
        }
        assert_eq!(k.at(l), Some(line));
        assert!(k.changes().is_empty());
    }

    #[test]
    fn a_chosen_key_wins_and_damage_is_left_out() {
        // As if the line tool had got its key only after that was chosen.
        let c = Changes::from([
            ("Tool/Union".into(), vec!["L".into(), "Ctrl+".into(), "Hyper+A".into(), "7".into(), "Ctrl+C".into(), "Escape".into()]),
            ("Gone/Nothing".into(), vec!["Q".into()]),
            ("Edit/Copy".into(), vec!["Shift+F7".into()]),
        ]);
        let k = Keymap::new(&c);
        let (line, union, copy) = (find(&k, "Line"), k.at((Modifiers::NONE, Key::L)).unwrap(), find(&k, "Copy"));
        assert_eq!((k.0[union].action.names().1, k.0[union].strokes.len(), k.0[line].strokes.len()), ("Union", 1, 0));
        // The system's keys for the clipboard stay.
        assert_eq!(k.0[copy].strokes, [(Modifiers::COMMAND, Key::C), (Modifiers::SHIFT, Key::F7)]);
        assert!(types(Key::I, 'ı') && types(Key::I, 'i') && !types(Key::U, 'ı'));
    }
}
