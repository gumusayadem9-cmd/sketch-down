//! Tags: named switches for the visibility of whatever carries them, sorted into folders.
//!
//! Things refer to a tag by its number, and 0 means none. Tags say nothing about
//! geometry: what has different tags still sticks together.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tag {
    pub id: u32,
    pub name: String,
    pub color: [u8; 3],
    #[serde(default = "yes")]
    pub visible: bool,
    /// Number of the folder it is in, or 0.
    #[serde(default)]
    pub folder: u32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Folder {
    pub id: u32,
    pub name: String,
    /// Switched off it hides everything in it.
    #[serde(default = "yes")]
    pub visible: bool,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tags {
    pub list: Vec<Tag>,
    pub folders: Vec<Folder>,
}

fn yes() -> bool {
    true
}

/// Colours that new tags are given in turn.
const COLORS: [[u8; 3]; 12] = [
    [214, 84, 70], [88, 150, 214], [104, 176, 96], [232, 178, 62], [150, 108, 196], [72, 178, 172],
    [226, 128, 62], [196, 92, 148], [134, 156, 72], [100, 112, 190], [170, 128, 96], [120, 136, 150],
];

fn free(taken: impl Iterator<Item = u32>) -> u32 {
    taken.max().unwrap_or(0).saturating_add(1)
}
/// "Etiket 2": the stem itself, else with the lowest number that is not taken.
fn free_name(stem: &str, taken: &[&str]) -> String {
    let names = std::iter::once(stem.to_owned()).chain((2..).map(|k| format!("{stem} {k}")));
    names.into_iter().find(|n| !taken.contains(&&n[..])).unwrap_or_default()
}

impl Tags {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.folders.is_empty()
    }
    pub fn get(&self, id: u32) -> Option<&Tag> {
        self.list.iter().find(|t| t.id == id)
    }
    /// Whether things with this tag are to be seen.
    pub fn shows(&self, id: u32) -> bool {
        id == 0 || self.get(id).is_none_or(|t| t.visible && self.shows_folder(t.folder))
    }
    fn shows_folder(&self, id: u32) -> bool {
        self.folders.iter().find(|f| f.id == id).is_none_or(|f| f.visible)
    }
    /// Tags whose things are not to be seen.
    pub fn off(&self) -> HashSet<u32> {
        self.list.iter().map(|t| t.id).filter(|t| !self.shows(*t)).collect()
    }
    pub fn add(&mut self, stem: &str) -> u32 {
        let id = free(self.list.iter().map(|t| t.id));
        let name = free_name(stem, &self.list.iter().map(|t| &t.name[..]).collect::<Vec<_>>());
        let color = COLORS[(id as usize - 1) % COLORS.len()];
        self.list.push(Tag { id, name, color, visible: true, folder: 0 });
        id
    }
    pub fn add_folder(&mut self, stem: &str) -> u32 {
        let id = free(self.folders.iter().map(|t| t.id));
        let name = free_name(stem, &self.folders.iter().map(|t| &t.name[..]).collect::<Vec<_>>());
        self.folders.push(Folder { id, name, visible: true });
        id
    }
    pub fn tag_mut(&mut self, id: u32, f: impl FnOnce(&mut Tag)) {
        if let Some(t) = self.list.iter_mut().find(|t| t.id == id) {
            f(t);
        }
    }
    pub fn folder_mut(&mut self, id: u32, f: impl FnOnce(&mut Folder)) {
        if let Some(t) = self.folders.iter_mut().find(|t| t.id == id) {
            f(t);
        }
    }
    /// The tags in the folder stay, outside of it.
    pub fn remove_folder(&mut self, id: u32) {
        self.folders.retain(|f| f.id != id);
        self.list.iter_mut().filter(|t| t.folder == id).for_each(|t| t.folder = 0);
    }
    /// Makes room for the tags `used` from another document; returns what their numbers
    /// have become. Tags of the same name are the same.
    pub fn adopt(&mut self, other: &Tags, used: &HashSet<u32>) -> HashMap<u32, u32> {
        let mut new = HashMap::new();
        for t in other.list.iter().filter(|t| used.contains(&t.id)) {
            let id = self.list.iter().find(|x| x.name == t.name).map(|x| x.id).unwrap_or_else(|| {
                let id = free(self.list.iter().map(|t| t.id));
                self.list.push(Tag { id, visible: true, folder: 0, ..t.clone() });
                id
            });
            new.insert(t.id, id);
        }
        new
    }
    /// Makes what was read from a file safe to use: numbers are unique and not 0.
    pub fn checked(mut self) -> Self {
        let mut seen = HashSet::from([0]);
        self.list.retain(|t| seen.insert(t.id));
        let mut seen = HashSet::from([0]);
        self.folders.retain(|t| seen.insert(t.id));
        self.list.iter_mut().filter(|t| !seen.contains(&t.folder)).for_each(|t| t.folder = 0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_switch_their_tags() {
        let mut t = Tags::default();
        let (a, b) = (t.add("T"), t.add("T"));
        let f = t.add_folder("F");
        assert_eq!((&t.list[0].name[..], &t.list[1].name[..]), ("T", "T 2"));
        t.list[1].folder = f;
        t.folders[0].visible = false;
        assert!(t.shows(0) && t.shows(a) && !t.shows(b) && t.shows(99));
        assert_eq!(t.off(), HashSet::from([b]));
        t.remove_folder(f);
        assert!(t.shows(b));
    }

    #[test]
    fn adopting_joins_equal_names() {
        let (mut a, mut b) = (Tags::default(), Tags::default());
        a.add("Duvar");
        b.add("Kapı");
        b.add("Duvar");
        b.add("Boş");
        let new = a.adopt(&b, &HashSet::from([1, 2]));
        assert_eq!(new, HashMap::from([(1, 2), (2, 1)]));
        assert_eq!(a.list.len(), 2);
    }

    #[test]
    fn damaged_numbers_are_dropped() {
        let t = |id, folder| Tag { id, name: "x".into(), color: [0; 3], visible: true, folder };
        let t = Tags { list: vec![t(0, 0), t(3, 7), t(3, 0)], folders: vec![] }.checked();
        assert_eq!(t.list.iter().map(|t| (t.id, t.folder)).collect::<Vec<_>>(), [(3, 0)]);
    }
}
