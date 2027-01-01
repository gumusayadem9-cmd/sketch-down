//! What has to be known about a .skp file around the parser: a repair of files it would
//! read wrongly, a guard against archives that unpack to far more than they are, and the
//! few things in newer files that it does not pass on.

use openskp::zip::ZipArchive;
use std::collections::{HashMap, HashSet};

/// Unpacked size of the archive that files of version 2021 and newer are.
const MOST_UNPACKED: u64 = 1 << 30;
/// Nesting of records that is followed.
const DEEPEST: usize = 48;

/// Where the archive begins; older files have none.
fn archive(data: &[u8]) -> Option<usize> {
    data[..data.len().min(4096)].windows(4).position(|w| w == b"PK\x03\x04")
}

/// Version of SketchUp that wrote the file, which it starts with: 17 for "{17.0.1}".
pub fn version(data: &[u8]) -> Option<u32> {
    let text: Vec<u8> = data[..data.len().min(256)].iter().copied().filter(|b| *b != 0).collect();
    let at = text.windows(2).position(|w| w[0] == b'{' && w[1].is_ascii_digit())?;
    let digits: String = text[at + 1..].iter().take_while(|b| b.is_ascii_digit()).take(4).map(|b| *b as char).collect();
    digits.parse().ok()
}

/// Whether an archive unpacks to more than any model needs.
pub fn bursts(data: &[u8]) -> bool {
    // A damaged list of contents is for the parser to refuse.
    let Some(zip) = archive(data).and_then(|at| ZipArchive::new(&data[at..]).ok()) else { return false };
    let sizes = (0..zip.len() as u32).filter_map(|i| zip.stat(i).ok()).map(|e| e.uncomp_size);
    sizes.fold(0, u64::saturating_add) > MOST_UNPACKED
}

/// Takes the quality out of the records of JPEG pictures in files of version 6 to 2020 and
/// returns how many there were.
///
/// Such a record is the number 1, the length, the picture, and its quality in percent. The
/// parser (openskp 1.11) does not know of the quality. It makes up for that in textures, but
/// after the preview picture of a component or a scene it reads on four bytes too early,
/// takes the quality for the number of things in the model, and silently leaves out the
/// rest. These files are read from front to back without any offsets, so that the four
/// bytes can go.
pub fn without_qualities(data: &[u8]) -> Option<Vec<u8>> {
    if archive(data).is_some() || !matches!(version(data), Some(6..=20)) {
        return None;
    }
    let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap_or_default()));
    let mut out = Vec::with_capacity(data.len());
    let (mut from, mut at) = (0, 8);
    while at + 3 < data.len() {
        if data[at..at + 3] != [0xff, 0xd8, 0xff] {
            at += 1;
            continue;
        }
        let end = word(at - 4).filter(|n| *n > 64 && word(at - 8) == Some(1)).and_then(|n| at.checked_add(n as usize));
        match end {
            Some(end) if matches!(word(end), Some(1..=100)) => {
                out.extend_from_slice(&data[from..end]);
                (from, at) = (end + 4, end + 4);
            }
            _ => at += 3,
        }
    }
    if from == 0 {
        return None;
    }
    out.extend_from_slice(&data[from..]);
    Some(out)
}

/// How many scenes a file up to version 2020 says it has. The parser gives none when it
/// cannot make out how they are written.
pub fn scenes(data: &[u8]) -> usize {
    // The count comes before the first mention of their class.
    let name = b"CViewPage";
    let at = data.windows(name.len()).position(|w| w == name).filter(|_| archive(data).is_none());
    let count = at.and_then(|at| data.get(at.checked_sub(10)?..at - 6)?.try_into().ok());
    count.map_or(0, u32::from_le_bytes).min(10_000) as usize
}

/// A folder of tags, with the numbers of the tags in it.
#[derive(Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub visible: bool,
    pub tags: Vec<i64>,
}

/// What the parser leaves out of files of version 2021 and newer.
#[derive(Default, Debug)]
pub struct Extra {
    pub folders: Vec<Folder>,
    /// Lasting numbers of the locked groups and components.
    pub locked: HashSet<i64>,
    /// How many dimensions of circles and lines that bend but cannot be modelled on there are.
    pub notes: usize,
    /// The model is not made of records to its end, and the parser stops where they break off.
    pub torn: bool,
}

// Records are a number of two bytes, a length of four and the content, which may be records.
const FOLDER: u16 = 0x3e80;
const FOLDER_NAME: u16 = 0x3e81;
const FOLDER_OFF: u16 = 0x3e82;
const FOLDER_FOLDERS: u16 = 0x3e83;
const FOLDER_TAGS: u16 = 0x3e84;
const LOOSE_LINE: u16 = 0x4844;
const ROUND_DIMENSION: u16 = 0x4c2c;
const PLACED: u16 = 0x1964;
const DRAWN: u16 = 0x07d0;
const DRAWN_FLAGS: u16 = 0x07d3;
const ENTITY: u16 = 0x05dc;
const ENTITY_ID: u16 = 0x05de;
const LOCKED: u8 = 0x20;

/// The records in `data`, unless it is something else.
fn records(data: &[u8]) -> Option<Vec<(u16, &[u8])>> {
    let (mut out, mut rest) = (vec![], data);
    while !rest.is_empty() {
        let (head, tail) = rest.split_at_checked(6)?;
        let n = u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize;
        let (body, next) = tail.split_at_checked(n)?;
        out.push((u16::from_le_bytes([head[0], head[1]]), body));
        rest = next;
    }
    Some(out)
}
fn child<'a>(data: &'a [u8], tag: u16) -> Option<&'a [u8]> {
    records(data)?.into_iter().find(|r| r.0 == tag).map(|r| r.1)
}
/// The lowest byte comes first.
fn number(b: &[u8]) -> i64 {
    b.iter().rev().fold(0, |v, b| v << 8 | *b as i64)
}
/// Numbers with their length in a byte before them.
fn numbers(mut data: &[u8]) -> Vec<i64> {
    let mut out = vec![];
    while let Some((&n, rest)) = data.split_first() {
        let Some((b, next)) = rest.split_at_checked(n as usize).filter(|_| (1..=8).contains(&n)) else { break };
        out.push(number(b));
        data = next;
    }
    out
}

pub fn extra(data: &[u8]) -> Extra {
    let mut out = Extra::default();
    let model = archive(data).and_then(|at| {
        let zip = ZipArchive::new(&data[at..]).ok()?;
        zip.extract(zip.locate(b"model.dat")?).ok()
    });
    if let Some(model) = model {
        match records(&model) {
            Some(top) => walk(&top, 0, &mut out),
            None => out.torn = true,
        }
    }
    out
}
fn walk(list: &[(u16, &[u8])], depth: usize, out: &mut Extra) {
    for (tag, body) in list {
        match *tag {
            FOLDER => {
                folder(body, None, depth, &mut out.folders);
                continue;
            }
            LOOSE_LINE | ROUND_DIMENSION => out.notes += 1,
            PLACED => out.locked.extend(locked(body)),
            _ => {}
        }
        if depth < DEEPEST && body.len() >= 6 && let Some(inner) = records(body) {
            walk(&inner, depth + 1, out);
        }
    }
}
fn locked(placed: &[u8]) -> Option<i64> {
    let drawn = child(placed, DRAWN)?;
    child(drawn, DRAWN_FLAGS)?.first().filter(|f| **f & LOCKED != 0)?;
    child(child(drawn, ENTITY)?, ENTITY_ID).filter(|n| (1..=8).contains(&n.len())).map(number)
}
/// Folders within folders are put side by side, as there is one level of them here. The
/// outermost has no name and stands for the whole list.
fn folder(body: &[u8], around: Option<(&str, bool)>, depth: usize, out: &mut Vec<Folder>) {
    let Some(list) = records(body) else { return };
    let of = |tag| list.iter().find(|r| r.0 == tag).map_or(&[][..], |r| r.1);
    let own = String::from_utf8_lossy(of(FOLDER_NAME)).into_owned();
    let on = of(FOLDER_OFF).first() != Some(&1);
    let (name, visible) = match around {
        Some((outer, shown)) if !outer.is_empty() => (format!("{outer} / {own}"), shown && on),
        _ => (own, on),
    };
    if around.is_some() {
        out.push(Folder { name: name.clone(), visible, tags: numbers(of(FOLDER_TAGS)) });
    }
    if depth < DEEPEST {
        for (_, inner) in records(of(FOLDER_FOLDERS)).unwrap_or_default().iter().filter(|r| r.0 == FOLDER) {
            folder(inner, Some((&name, visible)), depth + 1, out);
        }
    }
}

/// Names by number, for what is looked up often.
pub fn folder_of(folders: &[Folder]) -> HashMap<i64, usize> {
    folders.iter().enumerate().flat_map(|(i, f)| f.tags.iter().map(move |t| (*t, i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(tag: u16, body: &[u8]) -> Vec<u8> {
        [&tag.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body].concat()
    }
    /// A file with a picture in it, followed by what its format has there and then by `after`.
    fn classic(version: &str, kind: u32, picture: &[u8], after: &[u8]) -> Vec<u8> {
        let head: Vec<u8> = version.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [&[0xff, 0xfe, 0xff, 0x0e][..], &head, &kind.to_le_bytes(), &(picture.len() as u32).to_le_bytes(), picture, after].concat()
    }

    #[test]
    fn the_quality_of_pictures_is_taken_out_where_there_is_one() {
        let jpeg = [&[0xff, 0xd8, 0xff][..], &[7; 100]].concat();
        let end = [70, 0, 0, 0, 9, 9, 9];
        let data = classic("{17.0.1}", 1, &jpeg, &end);
        assert_eq!(version(&data), Some(17));
        assert_eq!(without_qualities(&data).unwrap(), classic("{17.0.1}", 1, &jpeg, &end[4..]));
        // Two in a row, without anything between them but the head of the second.
        let two = [&data[..data.len() - 3], &data[data.len() - 7 - jpeg.len() - 8..]].concat();
        assert_eq!(without_qualities(&two).unwrap().len(), two.len() - 8);
        for same in [
            classic("{5.0.1}", 1, &jpeg, &end),
            classic("{21.0.1}", 1, &jpeg, &end),
            classic("{17.0.1}", 2, &jpeg, &end),
            classic("{17.0.1}", 1, &jpeg, &[0, 0, 0, 0, 9]),
            classic("{17.0.1}", 1, &jpeg, &[70, 0]),
            classic("{17.0.1}", 1, &[1; 99], &end),
            b"{17".to_vec(),
            vec![],
        ] {
            assert!(without_qualities(&same).is_none());
        }
    }

    #[test]
    fn scenes_are_counted_in_older_files() {
        let data = [&[9, 9, 3, 0, 0, 0, 0xff, 0xff, 12, 0, 9, 0][..], b"CViewPage..."].concat();
        assert_eq!((scenes(&data), scenes(&data[4..]), scenes(b"CViewPage"), scenes(b"")), (3, 0, 0, 0));
    }

    #[test]
    fn folders_and_locks_are_found() {
        let id = |n: u8| record(ENTITY, &record(ENTITY_ID, &[n, 1]));
        let inner = [id(9), record(FOLDER_NAME, "İç".as_bytes()), record(FOLDER_OFF, &[0]), record(FOLDER_TAGS, &[2, 4, 19])].concat();
        let outer = [record(FOLDER_NAME, b"A"), record(FOLDER_FOLDERS, &record(FOLDER, &inner)), record(FOLDER_TAGS, &[1, 5, 1, 6]), record(FOLDER_OFF, &[1])].concat();
        let all = [record(FOLDER_NAME, b""), record(FOLDER_FOLDERS, &record(FOLDER, &outer))].concat();
        let placed = |n, flags| record(PLACED, &record(DRAWN, &[id(n), record(DRAWN_FLAGS, &[flags])].concat()));
        let data = record(1, &[record(2, &record(FOLDER, &all)), placed(7, 0x26), placed(8, 6), record(3, &[1, 2, 3]), record(LOOSE_LINE, &[0])].concat());
        let mut x = Extra::default();
        walk(&records(&data).unwrap(), 0, &mut x);
        let f = |name: &str, tags: &[i64]| Folder { name: name.into(), visible: false, tags: tags.into() };
        assert_eq!(x.folders, [f("A", &[5, 6]), f("A / İç", &[4 + 19 * 256])]);
        assert_eq!((x.locked, x.notes), (HashSet::from([256 + 7]), 1));
        // Cut short at any place, it is nothing at all.
        assert!((1..data.len()).all(|n| records(&data[..n]).is_none()));
        assert!(numbers(&[9, 1]).is_empty() && numbers(&[0, 1]).is_empty());
    }
}
