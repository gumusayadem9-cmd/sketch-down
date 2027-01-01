//! What is drawn about the model without being part of it: guides, dimensions and texts.
//!
//! Points are in the coordinates of the definition that holds the note. `doc::notes`
//! finds out what anchors hold on to and keeps them there.

use glam::{DAffine3, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    #[serde(flatten)]
    pub what: What,
    /// Like `Edge::hidden`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden: u32,
    /// See `tags`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// A guide without ends, through a point.
    Line { p: DVec3, d: DVec3 },
    /// A guide point, with a dashed line from where it was measured.
    Point {
        p: DVec3,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<DVec3>,
    },
    /// The distance between two anchors, or its part along an axis.
    Linear {
        ends: [Anchor; 2],
        /// From the middle between the ends to the middle of the dimension line.
        off: DVec3,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        along: Option<DVec3>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
    },
    /// The size of a circle or an arc.
    Round {
        centre: Anchor,
        rim: Anchor,
        /// From the centre to the text.
        off: DVec3,
        diameter: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
    },
    /// Text with a line to what it is about.
    Label { at: Anchor, off: DVec3, text: String, leader: bool },
    /// Text at a fixed place in the view, as fractions of its width and height.
    Screen { at: [f32; 2], text: String },
}

/// A point that follows the geometry it was put on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// Where it was when the document last changed.
    pub p: DVec3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Hold>,
    /// What it held on to is gone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
}

/// A place given by corners, as their weighted mean: one for a corner, two for a place on
/// an edge, three for one on a face or the centre of a circle. It stays right
/// when they are moved, turned or scaled.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Hold {
    /// Keys of the instances leading to the corners.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<u32>,
    pub corners: Vec<(u32, f64)>,
}

impl Anchor {
    pub fn free(p: DVec3) -> Self {
        Self { p, on: None, lost: false }
    }
}

impl Note {
    pub fn new(what: What) -> Self {
        Self { what, hidden: 0, tag: 0 }
    }
    pub fn is_guide(&self) -> bool {
        matches!(self.what, What::Line { .. } | What::Point { .. })
    }
    pub fn anchors(&self) -> Vec<&Anchor> {
        match &self.what {
            What::Linear { ends: [a, b], .. } => vec![a, b],
            What::Round { centre, rim, .. } => vec![centre, rim],
            What::Label { at, .. } => vec![at],
            _ => vec![],
        }
    }
    pub fn anchors_mut(&mut self) -> Vec<&mut Anchor> {
        match &mut self.what {
            What::Linear { ends: [a, b], .. } => vec![a, b],
            What::Round { centre, rim, .. } => vec![centre, rim],
            What::Label { at, .. } => vec![at],
            _ => vec![],
        }
    }
    /// Whether it no longer follows what it was made for.
    pub fn lost(&self) -> bool {
        self.anchors().iter().any(|a| a.lost)
    }
    /// The text as typed; empty for a measurement shown as it is.
    pub fn text(&self) -> Option<&str> {
        match &self.what {
            What::Linear { text, .. } | What::Round { text, .. } | What::Label { text, .. } | What::Screen { text, .. } => Some(text),
            _ => None,
        }
    }
    pub fn set_text(&mut self, new: String) {
        if let What::Linear { text, .. } | What::Round { text, .. } | What::Label { text, .. } | What::Screen { text, .. } = &mut self.what {
            *text = new;
        }
    }
    /// The point its offset starts from, and that offset.
    fn hanging(&mut self) -> Option<(DVec3, &mut DVec3)> {
        match &mut self.what {
            What::Linear { ends: [a, b], off, .. } => Some(((a.p + b.p) * 0.5, off)),
            What::Round { centre, off, .. } => Some((centre.p, off)),
            What::Label { at, off, .. } => Some((at.p, off)),
            _ => None,
        }
    }
    /// Takes it along with a transform. Anchors on something stay there, unless `all`.
    /// Their present places must be in `p`; `after` tells where they are afterwards.
    pub fn transform(&mut self, xf: &DAffine3, all: bool, after: impl Fn(&Anchor) -> DVec3) {
        match &mut self.what {
            What::Line { p, d } => (*p, *d) = (xf.transform_point3(*p), xf.transform_vector3(*d).normalize_or(*d)),
            What::Point { p, from } => {
                *p = xf.transform_point3(*p);
                from.iter_mut().for_each(|q| *q = xf.transform_point3(*q));
            }
            _ => {}
        }
        let text = self.hanging().map(|(at, off)| xf.transform_point3(at + *off));
        let mut whole = true;
        for a in self.anchors_mut() {
            let with = xf.transform_point3(a.p);
            a.p = if all || a.on.is_none() { with } else { after(a) };
            whole &= a.p.distance(with) < 1e-6;
        }
        if let Some((text, (at, off))) = text.zip(self.hanging()) {
            *off = text - at;
        }
        if let What::Linear { ends, off, along, .. } = &mut self.what {
            if whole && let Some(d) = along {
                *d = xf.transform_vector3(*d).normalize_or(*d);
            }
            // The line stays beside what it measures.
            let d = along.unwrap_or(ends[1].p - ends[0].p).normalize_or_zero();
            *off -= d * off.dot(d);
        }
    }
    /// The same about things that hold on to nothing here yet.
    pub fn loose(mut self) -> Self {
        for a in self.anchors_mut() {
            if !a.lost {
                a.on = None;
            }
        }
        self
    }
    /// Ends of the dimension line.
    pub fn span(&self) -> Option<[DVec3; 2]> {
        match &self.what {
            What::Linear { ends: [a, b], off, along, .. } => {
                let d = along.or((b.p - a.p).try_normalize())?;
                let (mid, half) = ((a.p + b.p) * 0.5 + *off, d * ((b.p - a.p).dot(d) * 0.5));
                Some([mid - half, mid + half])
            }
            What::Round { centre, rim, off, diameter, .. } => {
                let d = off.try_normalize()? * rim.p.distance(centre.p);
                Some([if *diameter { centre.p - d } else { centre.p }, centre.p + d])
            }
            _ => None,
        }
    }
    /// The lines that belong to it, guides apart.
    pub fn lines(&self) -> Vec<[DVec3; 2]> {
        match (&self.what, self.span()) {
            (What::Linear { ends: [a, b], .. }, Some([p, q])) => {
                vec![[a.p, p], [b.p, q], [p, q]].into_iter().filter(|[a, b]| a.distance(*b) > 1e-9).collect()
            }
            (What::Round { centre, off, .. }, Some([p, q])) => {
                // On to the text when that is outside.
                let end = if off.length() > q.distance(centre.p) { centre.p + *off } else { q };
                vec![[p, end]]
            }
            (What::Label { at, off, leader: true, .. }, _) if off.length() > 1e-9 => vec![[at.p, at.p + *off]],
            _ => vec![],
        }
    }
    /// Where the writing is, unless it is fixed to the view.
    pub fn text_at(&self) -> Option<DVec3> {
        match &self.what {
            What::Linear { .. } => self.span().map(|[a, b]| (a + b) * 0.5),
            What::Round { centre, off, .. } => Some(centre.p + *off),
            What::Label { at, off, .. } => Some(at.p + *off),
            _ => None,
        }
    }
    /// Whether what was read from a file can be used.
    pub fn valid(&self) -> bool {
        let ok = |a: &&Anchor| {
            let on = a.on.as_ref().is_none_or(|h| h.corners.len() <= 3 && h.corners.iter().all(|c| c.1.is_finite()));
            a.p.is_finite() && on
        };
        let own = match &self.what {
            What::Line { p, d } => p.is_finite() && (d.length() - 1.0).abs() < 1e-6,
            What::Point { p, from } => p.is_finite() && from.is_none_or(|f| f.is_finite()),
            What::Linear { off, along, .. } => off.is_finite() && along.is_none_or(|d| (d.length() - 1.0).abs() < 1e-6),
            What::Round { off, .. } | What::Label { off, .. } => off.is_finite(),
            What::Screen { at, .. } => at.iter().all(|x| (0.0..=1.0).contains(x)),
        };
        own && self.anchors().iter().all(ok) && self.text().is_none_or(|t| t.len() <= MOST_TEXT)
    }
}

/// Longest text, in bytes.
pub const MOST_TEXT: usize = 10_000;

/// Notes from a file, leaving out those that are damaged.
pub fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Note>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|v| Note::deserialize(v).ok()).filter(Note::valid).collect())
}
