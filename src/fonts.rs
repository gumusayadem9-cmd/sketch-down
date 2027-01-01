//! Outlines of text, from the fonts that come with the program and those of the system.

use eframe::egui::{FontDefinitions, FontFamily};
use glam::{DVec2, dvec2};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::tables::name::Name;
use skrifa::raw::{FontData, FontRead};
use skrifa::{FontRef, MetadataProvider};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Directions that differ by less than this at a point go on smoothly there.
const SMOOTH: f64 = 0.35;
/// How far chords may be from a curve, for letters of height 1.
const ROUGH: f64 = 0.004;
/// Bundled fonts, in the order in which they stand in for characters a font lacks.
const BUNDLED: [(&str, &str); 3] = [("Ubuntu", "Ubuntu-Light"), ("Hack", "Hack"), ("Noto Emoji", "NotoEmoji-Regular")];
const MOST_FILES: usize = 20_000;
/// The largest name table that is taken seriously.
const MOST_NAMES: u32 = 4 << 20;

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Bundled(&'static str),
    /// A file, and which of its fonts.
    File(PathBuf, u32),
}

/// One style of one family.
#[derive(Clone, Debug, PartialEq)]
pub struct Typeface {
    pub family: String,
    pub style: String,
    source: Source,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Centre,
    Right,
}

/// A closed contour. The solid parts are where contours wind around a point in sum.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub points: Vec<DVec2>,
    /// For each point, whether the segment that begins there is a piece of a curve.
    pub curved: Vec<bool>,
    /// For each point, whether the contour passes through without a corner.
    pub smooth: Vec<bool>,
}

// ---- finding fonts ------------------------------------------------------------------------

/// The fonts that are always there.
pub fn bundled() -> Vec<Typeface> {
    let face = |(family, key): (&str, &'static str)| Typeface { family: family.into(), style: "Regular".into(), source: Source::Bundled(key) };
    BUNDLED[..2].iter().copied().map(face).collect()
}

/// Those and the system's, by name. Takes a while when the disk is cold.
pub fn all() -> Vec<Typeface> {
    let mut files = vec![];
    folders().iter().for_each(|d| collect(d, 8, &mut files));
    let mut v = bundled();
    v.extend(files.iter().flat_map(|f| read_names(f).unwrap_or_default()));
    // The plain style, which not all call the same, leads its family.
    let plain = |s: &str| ["Regular", "Book", "Normal", "Roman"].iter().position(|p| *p == s).unwrap_or(9);
    v.sort_by_cached_key(|f| (f.family.to_lowercase(), plain(&f.style), f.style.clone()));
    v.dedup_by(|b, a| a.family == b.family && a.style == b.style);
    v
}

fn folders() -> Vec<PathBuf> {
    let var = |name: &str, rest: &str| std::env::var_os(name).map(|d| Path::new(&d).join(rest));
    let fixed = ["/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"];
    let own = [
        var("HOME", ".fonts"),
        var("HOME", ".local/share/fonts"),
        var("HOME", "Library/Fonts"),
        var("XDG_DATA_HOME", "fonts"),
        var("WINDIR", "Fonts"),
        var("LOCALAPPDATA", "Microsoft/Windows/Fonts"),
    ];
    fixed.into_iter().map(PathBuf::from).chain(own.into_iter().flatten()).collect()
}
fn collect(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for p in list.flatten().map(|e| e.path()) {
        let kind = p.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        if p.is_dir() {
            if depth > 0 {
                collect(&p, depth - 1, out);
            }
        } else if matches!(kind.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) && out.len() < MOST_FILES {
            out.push(p);
        }
    }
}

/// What the fonts in a file are called, without reading all of it: some are huge.
fn read_names(path: &Path) -> Option<Vec<Typeface>> {
    let mut f = File::open(path).ok()?;
    let mut at = |from: u32, len: u32| {
        let mut b = vec![0; len as usize];
        f.seek(SeekFrom::Start(from as u64)).ok()?;
        f.read_exact(&mut b).ok()?;
        Some(b)
    };
    let word = |b: &[u8], i: usize| b.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let head = at(0, 12)?;
    let starts = if &head[..4] == b"ttcf" {
        let n = word(&head, 8)?.min(64);
        let list = at(12, n * 4)?;
        (0..n as usize).map(|i| word(&list, i * 4)).collect::<Option<Vec<_>>>()?
    } else {
        vec![0]
    };
    let mut out = vec![];
    for (i, start) in starts.into_iter().enumerate() {
        let tables = at(start, 12).map(|h| u16::from_be_bytes([h[4], h[5]]) as u32).and_then(|n| at(start.checked_add(12)?, n * 16));
        let Some(tables) = tables else { continue };
        let entry = |tag: &[u8]| tables.chunks_exact(16).find(|t| &t[..4] == tag);
        // Pictures of letters have no outlines.
        if entry(b"glyf").or(entry(b"CFF ")).or(entry(b"CFF2")).is_none() {
            continue;
        }
        let names = entry(b"name").and_then(|t| Some((word(t, 8)?, word(t, 12)?))).filter(|t| t.1 <= MOST_NAMES);
        let Some((family, style)) = names.and_then(|(from, len)| at(from, len)).and_then(|b| called(&b)) else { continue };
        // A leading dot marks fonts that a system keeps for itself.
        if !family.starts_with('.') {
            out.push(Typeface { family, style, source: Source::File(path.into(), i as u32) });
        }
    }
    Some(out)
}
fn called(table: &[u8]) -> Option<(String, String)> {
    let names = Name::read(FontData::new(table)).ok()?;
    let find = |id: u16| {
        let all = names.name_record().iter().filter(|r| r.name_id().to_u16() == id && r.is_unicode());
        let best = all.min_by_key(|r| (r.language_id() != 0x409, r.platform_id() != 3))?;
        let s: String = best.string(names.string_data()).ok()?.chars().filter(|c| !c.is_control()).take(80).collect();
        Some(s.trim().to_string()).filter(|s| !s.is_empty())
    };
    // Where a family has more than four styles, the newer names keep them together.
    let style = find(17).or_else(|| find(2)).unwrap_or_else(|| "Regular".into());
    Some((find(16).or_else(|| find(1))?, style))
}

// ---- outlines -----------------------------------------------------------------------------

impl Typeface {
    fn bytes(&self) -> Option<(Vec<u8>, u32)> {
        match &self.source {
            Source::Bundled(key) => Some((FontDefinitions::default().font_data.get(*key)?.font.as_ref().as_ref().to_vec(), 0)),
            Source::File(p, i) => Some((std::fs::read(p).ok()?, *i)),
        }
    }
    /// The contours of a text whose capitals are `height` high. Its last line stands on
    /// y = 0 and it begins at x = 0. None when the font cannot be read.
    pub fn outline(&self, text: &str, align: Align, height: f64) -> Option<Vec<Outline>> {
        let own = self.bytes()?;
        let spare: Vec<_> = BUNDLED.iter().filter_map(|b| Typeface { family: String::new(), style: String::new(), source: Source::Bundled(b.1) }.bytes()).collect();
        let first = FontRef::from_index(&own.0, own.1).ok()?;
        let fonts: Vec<FontRef> = std::iter::once(first).chain(spare.iter().filter_map(|b| FontRef::from_index(&b.0, b.1).ok())).collect();
        let scale = height / capitals(&fonts[0]);
        let m = fonts[0].metrics(Size::unscaled(), LocationRef::default());
        let drop = (m.ascent - m.descent + m.leading).abs() as f64 * scale;
        let drop = if drop > height { drop } else { height * 1.6 };

        let lines: Vec<&str> = text.trim_end().lines().collect();
        let set: Vec<(Vec<Outline>, f64)> = lines.iter().map(|l| line(&fonts, l, height)).collect();
        let wide = set.iter().map(|l| l.1).fold(0.0, f64::max);
        let mut out = vec![];
        for (i, (glyphs, w)) in set.into_iter().enumerate() {
            let x = match align {
                Align::Left => 0.0,
                Align::Centre => (wide - w) * 0.5,
                Align::Right => wide - w,
            };
            let by = dvec2(x, (lines.len() - 1 - i) as f64 * drop);
            out.extend(glyphs.into_iter().map(|g| Outline { points: g.points.iter().map(|p| *p + by).collect(), ..g }));
        }
        let left = out.iter().flat_map(|o| &o.points).map(|p| p.x).fold(f64::INFINITY, f64::min);
        out.iter_mut().flat_map(|o| &mut o.points).for_each(|p| p.x -= left);
        Some(out)
    }
}

/// Height of capitals in the units of a font.
fn capitals(f: &FontRef) -> f64 {
    let m = f.metrics(Size::unscaled(), LocationRef::default());
    let h = || {
        let g = f.charmap().map('H')?;
        f.glyph_metrics(Size::unscaled(), LocationRef::default()).bounds(g).map(|b| b.y_max)
    };
    let sane = |v: &f32| *v > m.units_per_em as f32 * 0.1;
    m.cap_height.filter(sane).or_else(h).filter(sane).map_or(m.units_per_em.max(1) as f64 * 0.7, |v| v as f64)
}

/// One line from x = 0, and how long it is.
fn line(fonts: &[FontRef], text: &str, height: f64) -> (Vec<Outline>, f64) {
    let (mut out, mut x) = (vec![], 0.0);
    for c in text.chars().map(|c| if c == '\t' { ' ' } else { c }) {
        let found = fonts.iter().find_map(|f| f.charmap().map(c).filter(|g| g.to_u32() != 0).map(|g| (f, g)));
        let Some((font, glyph)) = found else { continue };
        let scale = height / capitals(font);
        let mut pen = Pen { scale, rough: height * ROUGH, at: dvec2(x, 0.0), ..Default::default() };
        if let Some(g) = font.outline_glyphs().get(glyph)
            && g.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen).is_ok()
        {
            pen.finish();
            out.append(&mut pen.out);
        }
        x += font.glyph_metrics(Size::unscaled(), LocationRef::default()).advance_width(glyph).unwrap_or(0.0) as f64 * scale;
    }
    (out, x)
}

/// The letters of the program's own texts, as outlines.
pub struct Letters {
    /// Files of the fonts tried one after the other, and how much larger than asked for each is drawn.
    fonts: Vec<(Vec<u8>, f64)>,
    known: HashMap<char, Vec<Outline>>,
}

impl Letters {
    pub fn new() -> Self {
        let d = FontDefinitions::default();
        let names = d.families.get(&FontFamily::Proportional).into_iter().flatten();
        let fonts = names.filter_map(|n| d.font_data.get(n)).map(|f| (f.font.as_ref().as_ref().to_vec(), f.tweak.scale as f64)).collect();
        Self { fonts, known: HashMap::new() }
    }
    /// A letter of size 1 standing at the origin, with Y up.
    pub fn of(&mut self, c: char) -> &[Outline] {
        let fonts = &self.fonts;
        self.known.entry(c).or_insert_with(|| {
            let draw = |(bytes, scale): &(Vec<u8>, f64)| {
                let f = FontRef::from_index(bytes, 0).ok()?;
                let g = f.charmap().map(c).filter(|g| g.to_u32() != 0)?;
                let em = f.metrics(Size::unscaled(), LocationRef::default()).units_per_em.max(1) as f64;
                let mut pen = Pen { scale: scale / em, rough: 0.002, ..Default::default() };
                f.outline_glyphs().get(g)?.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen).ok()?;
                pen.finish();
                Some(pen.out)
            };
            fonts.iter().find_map(draw).unwrap_or_default()
        })
    }
}

/// Collects contours as lines and curves given by two to four points.
#[derive(Default)]
struct Pen {
    scale: f64,
    rough: f64,
    at: DVec2,
    pieces: Vec<Vec<DVec2>>,
    here: DVec2,
    out: Vec<Outline>,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> DVec2 {
        dvec2(x as f64, y as f64) * self.scale + self.at
    }
    fn add(&mut self, rest: &[DVec2]) {
        let mut p = vec![self.here];
        p.extend(rest);
        self.here = rest[rest.len() - 1];
        if p.iter().any(|q| q.distance(p[0]) > 1e-9) {
            self.pieces.push(p);
        }
    }
    fn finish(&mut self) {
        let Some(start) = self.pieces.first().map(|p| p[0]) else { return };
        self.add(&[start]);
        let pieces = std::mem::take(&mut self.pieces);
        let n = pieces.len();
        let leaving = |p: &[DVec2]| p.iter().find(|q| q.distance(p[0]) > 1e-9).map_or(DVec2::X, |q| (*q - p[0]).normalize());
        let arriving = |p: &[DVec2]| -leaving(&p.iter().rev().copied().collect::<Vec<_>>());
        let mut o = Outline::default();
        for (i, p) in pieces.iter().enumerate() {
            let before = &pieces[(i + n - 1) % n];
            let turn = arriving(before).angle_to(leaving(p)).abs();
            if before.len() == 2 && p.len() == 2 && turn < 1e-6 {
                continue;
            }
            let k = chords(p, self.rough);
            for j in 0..k {
                o.points.push(bezier(p, j as f64 / k as f64));
                o.curved.push(p.len() > 2);
                o.smooth.push(if j > 0 { true } else { turn < SMOOTH && (p.len() > 2 || before.len() > 2) });
            }
        }
        if o.points.len() > 2 {
            self.out.push(o);
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.here = self.p(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(&[self.p(x, y)]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add(&[self.p(x1, y1), self.p(x, y)]);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add(&[self.p(x1, y1), self.p(x2, y2), self.p(x, y)]);
    }
    fn close(&mut self) {
        self.finish();
    }
}

fn bezier(p: &[DVec2], t: f64) -> DVec2 {
    let mut p = p.to_vec();
    while p.len() > 1 {
        p = p.windows(2).map(|w| w[0].lerp(w[1], t)).collect();
    }
    p[0]
}
/// Into how many chords to divide a piece to stay within `rough` of it.
fn chords(p: &[DVec2], rough: f64) -> usize {
    let n = p.len() - 1;
    let bend = p.windows(3).map(|w| (w[0] - w[1] * 2.0 + w[2]).length()).fold(0.0, f64::max);
    ((n * (n - 1)) as f64 / 8.0 * bend / rough).sqrt().ceil().clamp(1.0, 24.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(o: &Outline) -> f64 {
        let n = o.points.len();
        (0..n).map(|i| o.points[i].perp_dot(o.points[(i + 1) % n])).sum::<f64>() * 0.5
    }

    #[test]
    fn capitals_are_as_high_as_asked_for() {
        for f in bundled() {
            let o = f.outline("H", Align::Left, 2.0).unwrap();
            let y = o.iter().flat_map(|o| &o.points).map(|p| p.y);
            let (lo, hi) = y.fold((1e9, -1e9), |(l, h): (f64, f64), y| (l.min(y), h.max(y)));
            assert!(lo.abs() < 0.01 && (hi - 2.0).abs() < 0.1, "{} {lo} {hi}", f.family);
            assert!(o.iter().all(|o| o.smooth.iter().all(|s| !s)), "an H has no curves");
        }
    }
    #[test]
    fn letters_of_the_program() {
        let mut l = Letters::new();
        // With a hole, with marks, empty and unknown.
        for (c, n) in [('O', 2), ('İ', 2), ('ş', 1), ('ğ', 3), (' ', 0), ('\u{e000}', 0)] {
            assert_eq!(l.of(c).len(), n, "{c}");
        }
        let high = l.of('H').iter().flat_map(|o| &o.points).map(|p| p.y).fold(0.0, f64::max);
        assert!((0.6..0.75).contains(&high), "{high}");
    }
    #[test]
    fn letters_have_holes_and_lines_go_down() {
        let f = &bundled()[0];
        let o = f.outline("O", Align::Left, 1.0).unwrap();
        assert_eq!(o.len(), 2);
        assert!(area(&o[0]) * area(&o[1]) < 0.0);
        assert!(o.iter().all(|o| o.smooth.iter().filter(|s| **s).count() > 12));
        let two = f.outline("I\nI", Align::Left, 1.0).unwrap();
        assert_eq!(two.len(), 2);
        assert!(two[0].points.iter().all(|p| p.y > 1.2) && two[1].points.iter().all(|p| p.y < 1.1));
        for (align, x) in [(Align::Left, 0.0), (Align::Centre, 0.5), (Align::Right, 1.0)] {
            let all = f.outline("HHHH\nI", align, 1.0).unwrap();
            let wide = all.iter().flat_map(|o| &o.points).map(|p| p.x).fold(0.0, f64::max);
            let mid = all.last().unwrap().points.iter().map(|p| p.x).sum::<f64>() / all.last().unwrap().points.len() as f64;
            assert!((mid / wide - x).abs() < 0.06, "{align:?} {mid} {wide}");
        }
    }
    #[test]
    fn turkish_letters_and_strange_ones() {
        for f in bundled() {
            for c in "ğüşıöçĞÜŞİÖÇ".chars() {
                assert!(!f.outline(&c.to_string(), Align::Left, 1.0).unwrap().is_empty(), "{c}");
            }
            assert!(f.outline(" \n\t\n", Align::Left, 1.0).unwrap().is_empty());
            assert!(!f.outline("a\u{0}\u{10FFFF}b", Align::Right, 1.0).unwrap().is_empty());
        }
    }
    #[test]
    fn broken_fonts_are_refused() {
        let dir = std::env::temp_dir().join(format!("sketch-down-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = bundled()[0].bytes().unwrap().0;
        for (i, bytes) in [vec![], good[..40].to_vec(), good[..good.len() / 2].to_vec(), vec![0xff; 4000], b"ttcf\0\0\0\0\xff\xff\xff\xff".to_vec()].into_iter().enumerate() {
            let p = dir.join(format!("{i}.ttf"));
            std::fs::write(&p, bytes).unwrap();
            read_names(&p);
            let f = Typeface { family: "x".into(), style: "x".into(), source: Source::File(p, 0) };
            f.outline("abc", Align::Left, 1.0);
        }
        let p = dir.join("good.ttf");
        std::fs::write(&p, good).unwrap();
        let named = read_names(&p).unwrap();
        assert!(named[0].family.starts_with("Ubuntu"), "{named:?}");
        assert_eq!(named[0].outline("abc", Align::Left, 1.0), bundled()[0].outline("abc", Align::Left, 1.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
