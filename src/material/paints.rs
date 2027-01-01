//! What the two sides of a face are painted with.

use super::{Paint, Uv};
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// Without a place of its own a picture lies on either side as it would on the front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "PaintsFile", into = "PaintsFile")]
pub struct Paints {
    pub front: Option<Paint>,
    pub back: Option<Paint>,
}

/// Older files know one paint, which shows on both sides; it is still written where that is so.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PaintsFile {
    Both(Option<Paint>),
    Each([Option<Paint>; 2]),
}

impl From<PaintsFile> for Paints {
    fn from(f: PaintsFile) -> Self {
        match f {
            PaintsFile::Both(p) => p.into(),
            PaintsFile::Each([front, back]) => Self { front, back },
        }
    }
}
impl From<Paints> for PaintsFile {
    fn from(p: Paints) -> Self {
        if p.front == p.back { Self::Both(p.front) } else { Self::Each([p.front, p.back]) }
    }
}
/// On both sides.
impl From<Option<Paint>> for Paints {
    fn from(p: Option<Paint>) -> Self {
        Self { front: p, back: p }
    }
}

impl Paints {
    pub fn on(&self, back: bool) -> Option<Paint> {
        if back { self.back } else { self.front }
    }
    pub fn on_mut(&mut self, back: bool) -> &mut Option<Paint> {
        if back { &mut self.back } else { &mut self.front }
    }
    pub fn any(&self) -> impl Iterator<Item = Paint> + use<> {
        [self.front, self.back].into_iter().flatten()
    }
    /// Unpainted sides take the other's paint.
    pub fn or(self, other: impl Into<Self>) -> Self {
        let other = other.into();
        Self { front: self.front.or(other.front), back: self.back.or(other.back) }
    }
    pub fn map(self, f: impl Fn(Paint) -> Option<Paint>) -> Self {
        Self { front: self.front.and_then(&f), back: self.back.and_then(&f) }
    }
    /// For a face that now looks the other way, so that nothing changes in what is seen.
    pub fn turned(self) -> Self {
        Self { front: self.back, back: self.front }
    }
    /// Whether two coplanar faces looking the same way would look like one.
    pub fn joins(a: Self, b: Self, n: DVec3) -> bool {
        Paint::joins(a.front, b.front, n) && Paint::joins(a.back, b.back, n)
    }
    /// Where the picture on one side lies.
    pub fn uv(&self, back: bool, n: DVec3) -> Option<Uv> {
        let p = self.on(back)?;
        p.id()?;
        Some(p.uv().map_or_else(|| Uv::aligned(n), |uv| uv.on(n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_keep_both_sides() {
        let (red, wood) = (Some(Paint::from([200, 0, 0])), Some(Paint::of(7).placed(Uv::aligned(DVec3::X))));
        for (front, back) in [(red, red), (red, None), (None, wood), (wood, red), (None, None), (wood, wood)] {
            let p = Paints { front, back };
            let text = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Paints>(&text).unwrap(), p, "{text}");
        }
        for (text, p) in [("[1,2,3]", Some([1, 2, 3].into())), ("{\"mat\":9}", Some(Paint::of(9))), ("null", None)] {
            assert_eq!(serde_json::from_str::<Paints>(text).unwrap(), Paints::from(p));
        }
        let text = serde_json::to_string(&Paints::from(red)).unwrap();
        assert_eq!(text, "[200,0,0]", "readable by older programs");
    }
}
