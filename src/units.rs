//! Length parsing and formatting. Lengths are metres internally.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    M,
    Cm,
    Mm,
}

impl Unit {
    pub const ALL: [Unit; 3] = [Unit::M, Unit::Cm, Unit::Mm];

    pub fn name(self) -> &'static str {
        match self {
            Unit::M => "m",
            Unit::Cm => "cm",
            Unit::Mm => "mm",
        }
    }
    fn scale(self) -> f64 {
        match self {
            Unit::M => 1.0,
            Unit::Cm => 0.01,
            Unit::Mm => 0.001,
        }
    }
    pub fn fmt(self, v: f64) -> String {
        let digits = match self {
            Unit::M => 3,
            Unit::Cm => 1,
            Unit::Mm => 0,
        };
        format!("{:.*} {}", digits, v / self.scale(), self.name())
    }
    /// Accepts `2.5`, `2,5`, `250cm`, `2500 mm`, `2.5m`.
    pub fn parse(self, s: &str) -> Option<f64> {
        let s = s.trim().to_lowercase();
        let (num, unit) = if let Some(n) = s.strip_suffix("mm") {
            (n, Unit::Mm)
        } else if let Some(n) = s.strip_suffix("cm") {
            (n, Unit::Cm)
        } else if let Some(n) = s.strip_suffix('m') {
            (n, Unit::M)
        } else {
            (&s[..], self)
        };
        let v: f64 = num.trim().replace(',', ".").parse().ok()?;
        v.is_finite().then_some(v * unit.scale())
    }
    /// Two lengths: `3;4`, `3x4`, `3*4`, or `3,4`.
    pub fn parse_pair(self, s: &str) -> Option<(f64, f64)> {
        let s = s.to_lowercase();
        let (a, b) = s.split_once([';', 'x', '*']).or_else(|| s.split_once(','))?;
        Some((self.parse(a)?, self.parse(b)?))
    }
}

#[cfg(test)]
mod tests {
    use super::Unit::*;

    #[test]
    fn parsing() {
        assert_eq!(M.parse("2,5"), Some(2.5));
        assert_eq!(M.parse("250cm"), Some(2.5));
        assert_eq!(Cm.parse("50"), Some(0.5));
        assert_eq!(Cm.parse("2 m"), Some(2.0));
        assert_eq!(M.parse("abc"), None);
        assert_eq!(M.parse("inf"), None);
        assert_eq!(M.parse_pair("3;4"), Some((3.0, 4.0)));
        assert_eq!(M.parse_pair("3,5x4"), Some((3.5, 4.0)));
        assert_eq!(M.parse_pair("3,4"), Some((3.0, 4.0)));
        assert_eq!(M.parse_pair("3"), None);
    }
}
