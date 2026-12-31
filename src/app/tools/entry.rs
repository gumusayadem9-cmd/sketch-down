//! Reading the more elaborate things typed into the transform tools.

use crate::units::Unit;
use glam::DVec3;

/// More copies than this are taken for a slip of the finger.
const MOST: usize = 1000;

/// What to make of the copy just placed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Array {
    /// Repeat the step: `5x`, `5*`, `x5`, `*5`.
    Times(usize),
    /// Divide the way there: `5/`, `/5`.
    Divide(usize),
}

impl Array {
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_lowercase();
        let mark = ['x', '*', '/'];
        let n = t.strip_prefix(mark).or_else(|| t.strip_suffix(mark))?;
        let n = n.trim().parse().ok().filter(|n| (1..=MOST).contains(n))?;
        Some(if t.contains('/') { Self::Divide(n) } else { Self::Times(n) })
    }
    /// Where the copies go, as multiples of the first one's step.
    pub fn steps(array: Option<Self>) -> Vec<f64> {
        match array {
            None => vec![1.0],
            Some(Self::Times(n)) => (1..=n).map(|k| k as f64).collect(),
            Some(Self::Divide(n)) => (1..=n).map(|k| k as f64 / n as f64).collect(),
        }
    }
}

/// `[x;y;z]` from the origin, or `<x;y;z>` from where the operation began.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Coords {
    Absolute(DVec3),
    Relative(DVec3),
}

impl Coords {
    pub fn parse(unit: Unit, text: &str) -> Option<Self> {
        let t = text.trim();
        let (make, inner): (fn(DVec3) -> Self, _) = if let Some(s) = t.strip_prefix('[') {
            (Self::Absolute, s.strip_suffix(']').unwrap_or(s))
        } else {
            let s = t.strip_prefix('<')?;
            (Self::Relative, s.strip_suffix('>').unwrap_or(s))
        };
        let [x, y, z] = list(inner)[..] else { return None };
        Some(make(DVec3::new(unit.parse(x)?, unit.parse(y)?, unit.parse(z)?)))
    }
}

/// Splits at semicolons. Commas separate only when there is no semicolon and more than
/// one of them, because a single one is a decimal comma.
pub fn list(text: &str) -> Vec<&str> {
    if text.contains(';') {
        text.split(';').collect()
    } else if text.matches(',').count() > 1 {
        text.split(',').collect()
    } else {
        vec![text]
    }
}

pub fn number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())
}

/// Radians from degrees, or from a slope given as `rise:run`.
pub fn angle(text: &str) -> Option<f64> {
    if let Some((rise, run)) = text.split_once(':') {
        let (rise, run) = (number(rise)?, number(run)?);
        return (rise != 0.0 || run != 0.0).then(|| rise.atan2(run));
    }
    number(text).filter(|a| a.abs() <= 360.0).map(f64::to_radians)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    #[test]
    fn arrays() {
        for t in ["5x", "5*", "x5", "*5", " 5X "] {
            assert_eq!(Array::parse(t), Some(Array::Times(5)), "{t}");
        }
        for t in ["5/", "/5"] {
            assert_eq!(Array::parse(t), Some(Array::Divide(5)), "{t}");
        }
        for t in ["5", "0x", "-2x", "1.5x", "3x4", "x", "/", "99999x", "2/3"] {
            assert_eq!(Array::parse(t), None, "{t}");
        }
        assert_eq!(Array::steps(Some(Array::Times(3))), [1., 2., 3.]);
        assert_eq!(Array::steps(Some(Array::Divide(4))), [0.25, 0.5, 0.75, 1.]);
    }

    #[test]
    fn coordinates() {
        let p = |t| Coords::parse(Unit::M, t);
        assert_eq!(p("[1,2,3]"), Some(Coords::Absolute(dvec3(1., 2., 3.))));
        assert_eq!(p("[1,5;-2;30cm]"), Some(Coords::Absolute(dvec3(1.5, -2., 0.3))));
        assert_eq!(p("<0;0;1.5>"), Some(Coords::Relative(dvec3(0., 0., 1.5))));
        assert_eq!(p("<1;2;3"), Some(Coords::Relative(dvec3(1., 2., 3.))));
        for t in ["1;2;3", "[1;2]", "[1,5]", "[a;b;c]", "[", "<>"] {
            assert_eq!(p(t), None, "{t}");
        }
    }

    #[test]
    fn angles() {
        assert_eq!(angle("90"), Some(std::f64::consts::FRAC_PI_2));
        assert_eq!(angle("-22,5"), Some(-22.5f64.to_radians()));
        assert!((angle("3:12").unwrap().tan() - 0.25).abs() < 1e-12);
        assert_eq!(angle("1:0"), Some(std::f64::consts::FRAC_PI_2));
        for t in ["0:0", "400", "x", "1:", "inf"] {
            assert_eq!(angle(t), None, "{t}");
        }
    }
}
