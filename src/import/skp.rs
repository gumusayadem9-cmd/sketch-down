//! SketchUp files, version 3 to the newest, by way of the `openskp` parser.
//!
//! The format is not documented and the files may come from anywhere, so all of this runs
//! in a process of its own, see `worker`: `read` turns the bytes of a file into a document
//! and a report of what has no counterpart here. Writing these files is not offered.

mod build;
mod container;
mod paint;
mod views;
pub mod worker;

#[cfg(test)]
mod tests;

use super::Trouble;
use crate::doc::{Doc, Whole};
use crate::tags::{Folder, Tag, Tags};
use crate::units::{Unit, Units};
use openskp::ParseOptions;
use openskp::model::SkpModel;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Larger files are refused.
pub const MOST_FILE: u64 = 512 << 20;
const MOST_TEXT: usize = 10_000;
/// Files up to this version have a form that the parser reads front to back and may lose track of.
const LAST_OLD: u32 = 2020;
/// Looks at so many edges and faces to find what notes hold on to.
const NOTE_EFFORT: u64 = 100_000_000;

/// Something in the file that did not come along, or not as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Loss {
    /// The file is damaged, and what comes after that is missing.
    Torn,
    /// Things in the scene that could not be read.
    Unread,
    Faces,
    Edges,
    /// Groups and components whose content is not in the file.
    Missing,
    /// Groups within themselves or nested too deeply.
    Nested,
    /// Groups scaled to nothing.
    Flat,
    Notes,
    /// Materials beyond the number that is kept.
    Materials,
    Textures,
    /// Pictures stretched in perspective or projected from somewhere else, kept nearly as they were.
    Warped,
    /// Another material on the back of a face.
    Backs,
    /// Faces a little out of plane, which were split into triangles.
    Bent,
    /// Names of single copies of a component.
    Names,
    /// Which section planes cut, in older files.
    SectionStates,
    /// Cameras that were tilted sideways.
    Rolled,
    /// Components that change by rules, which stay as they are now.
    Dynamic,
    /// Scenes that could not be read, or are more than are kept.
    Scenes,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Version of SketchUp that wrote the file, as a year where it is one.
    pub version: u32,
    pub faces: usize,
    pub edges: usize,
    pub groups: usize,
    pub components: usize,
    pub materials: usize,
    pub tags: usize,
    pub scenes: usize,
    pub notes: usize,
    pub sections: usize,
    /// How far everything was moved to be near the origin, in metres.
    pub moved: Option<f64>,
    pub lost: BTreeMap<Loss, usize>,
}

impl Report {
    fn add(&mut self, l: Loss, n: usize) {
        if n > 0 {
            *self.lost.entry(l).or_default() += n;
        }
    }
    /// Whether the file is of a kind in which parts can be missing without a sign of it.
    pub fn old(&self) -> bool {
        self.version <= LAST_OLD
    }
}

/// Reads the bytes of a file. `tell` is given the share that is done, and may end the process.
pub fn read(data: Vec<u8>, tell: impl Fn(f32) + Send + Sync + Clone + 'static) -> Result<(Doc, Report), Trouble> {
    if data.len() as u64 > MOST_FILE || container::bursts(&data) {
        return Err(Trouble::TooLarge);
    }
    let version = container::version(&data).ok_or(Trouble::Damaged)?;
    let data = container::without_qualities(&data).unwrap_or(data);
    let parsing = tell.clone();
    let options = ParseOptions::new().with_progress(move |p| {
        // Stages are of very different length, and how long is not known.
        let stage = p.stage as u32 as f32;
        parsing((stage + p.current as f32 / p.total.max(1) as f32).min(6.0) / 6.0 * 0.5);
    });
    let m = openskp::parse_skp(&data, &options).map_err(|_| Trouble::Damaged)?;
    let extra = container::extra(&data);
    let scenes = container::scenes(&data);
    drop(data);
    let (doc, mut report) = convert(&m, version, extra, &|x| tell(0.5 + 0.4 * x))?;
    if m.pages.is_empty() {
        report.add(Loss::Scenes, scenes);
    }
    Ok((doc, report))
}

fn convert(m: &SkpModel, version: u32, mut extra: container::Extra, tell: &dyn Fn(f32)) -> Result<(Doc, Report), Trouble> {
    // Versions are numbered by the year since 2013.
    let version = if version >= 13 { 2000 + version } else { version };
    let old = version <= LAST_OLD;
    let mut b = build::Builder::new(m, old);
    let tags = tags(m, &extra, &mut b);
    b.locked = std::mem::take(&mut extra.locked);
    b.wanted = m.pages.iter().flat_map(|p| &p.hidden_entity_ids).copied().collect();
    if let Some(c) = &m.camera {
        b.screen = views::screen(c);
    }
    b.all(tell)?;

    let mut report = std::mem::take(&mut b.report);
    report.version = version;
    report.add(Loss::Unread, m.unread_root_entities);
    report.add(Loss::Notes, extra.notes);
    report.add(Loss::Torn, extra.torn as usize);
    report.add(Loss::Dynamic, m.definitions.values().filter(|d| d.parsed_dictionaries.contains_key("dynamic_attributes")).count());
    let planes: usize = b.parts.iter().map(|p| p.sections.list.len()).sum();
    if old {
        report.add(Loss::SectionStates, planes);
    }
    for p in &b.parts[1..] {
        *if p.component { &mut report.components } else { &mut report.groups } += 1;
    }
    for p in &b.parts {
        report.faces += p.model.faces().count();
        report.edges += p.model.edges().count();
        report.notes += p.notes.len();
    }
    (report.sections, report.tags, report.materials) = (planes, tags.list.len(), b.paints.all.iter().count());
    report.scenes = m.pages.len();
    let materials = std::mem::take(&mut b.paints.all);
    let parts = std::mem::take(&mut b.parts);
    let mut doc = Doc::from_whole(Whole { parts, materials, tags, units: m.units.as_deref().and_then(units) });
    views::add(&mut doc, m, &b, version, &mut report);
    doc.attach_notes(NOTE_EFFORT);
    if doc.is_empty() && doc.sections.is_empty() {
        return Err(if extra.torn { Trouble::Damaged } else { Trouble::Empty });
    }
    Ok((doc, report))
}

fn tags(m: &SkpModel, extra: &container::Extra, b: &mut build::Builder) -> Tags {
    let mut all = Tags::default();
    let folders = container::folder_of(&extra.folders);
    for (i, f) in extra.folders.iter().enumerate() {
        all.folders.push(Folder { id: i as u32 + 1, name: clean(&f.name), visible: f.visible });
    }
    // The first is what things have that were given none.
    for (i, l) in m.layers.iter().enumerate() {
        let id = i as u32;
        b.tags.entry(l.name.clone()).or_insert(id);
        if let Some(n) = l.id {
            b.tag_numbers.insert(n, id);
        }
        if i > 0 {
            let folder = l.id.and_then(|n| folders.get(&n)).map_or(0, |f| *f as u32 + 1);
            all.list.push(Tag { id, name: clean(&l.name), color: l.color, visible: !l.hidden, folder });
        }
    }
    all
}

/// The file tells the unit by name; how lengths are written it keeps elsewhere.
fn units(name: &str) -> Option<Units> {
    let known: HashMap<&str, Unit> = [("inch", Unit::In), ("feet", Unit::Ft), ("foot", Unit::Ft), ("mill", Unit::Mm), ("cent", Unit::Cm), ("mete", Unit::M)].into();
    let start: String = name.trim().chars().take(4).collect::<String>().to_lowercase();
    known.get(&start[..]).map(|u| Units::of(*u))
}

/// A name without what cannot be shown.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned()
}
