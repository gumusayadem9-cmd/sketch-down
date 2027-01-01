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
    /// Metres.
    pub fn scale(self) -> f64 {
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
    /// Accepts `2.5`, `2,5`, `250cm`, `2500 mm`, `2.5m`, and feet and inches: `3'`, `6"`, `3' 6"`, `5 1/2"`.
    pub fn parse(self, s: &str) -> Option<f64> {
        let s = s.trim().to_lowercase();
        if s.contains(['\'', '"']) {
            return imperial(&s);
        }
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
    /// Three lengths in square brackets for a place, in angle brackets for a displacement.
    pub fn parse_coordinates(self, s: &str) -> Option<Coordinates> {
        let s = s.trim();
        // The closing bracket may be left out.
        let (list, relative) = match (s.strip_prefix('['), s.strip_prefix('<')) {
            (Some(l), _) => (l.strip_suffix(']').unwrap_or(l), false),
            (_, Some(l)) => (l.strip_suffix('>').unwrap_or(l), true),
            _ => return None,
        };
        let sep = if list.contains(';') { ';' } else { ',' };
        let v: Vec<f64> = list.split(sep).map(|x| self.parse(x)).collect::<Option<_>>()?;
        let v = v.try_into().ok()?;
        Some(if relative { Coordinates::By(v) } else { Coordinates::At(v) })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Coordinates {
    /// `[x,y,z]`, from the origin.
    At([f64; 3]),
    /// `<x,y,z>`, from the start of the operation.
    By([f64; 3]),
}

fn imperial(s: &str) -> Option<f64> {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |s| (true, s));
    let (feet, inches) = s.split_once('\'').map_or(("", s), |(f, i)| (f, i));
    // `3'6` is as good as `3'6"`.
    let inches = inches.trim().strip_suffix('"').unwrap_or(inches).trim();
    if feet.is_empty() && inches.is_empty() {
        return None;
    }
    let part = |s: &str| -> Option<f64> {
        let mut sum = 0.0;
        for w in s.split_whitespace() {
            let v = match w.split_once('/') {
                Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok()?,
                None => w.replace(',', ".").parse().ok()?,
            };
            sum += v;
        }
        (sum.is_finite() && sum >= 0.0).then_some(sum)
    };
    let v = part(feet)? * 0.3048 + part(inches)? * 0.0254;
    Some(if neg { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::Coordinates::*;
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
        assert_eq!(M.parse_pair("3';6\""), Some((3.0 * 0.3048, 6.0 * 0.0254)));
    }

    #[test]
    fn feet_and_inches() {
        for (s, inches) in
            [("3'", 36.0), ("6\"", 6.0), ("3' 6\"", 42.0), ("3'6", 42.0), ("-3'6\"", -42.0), ("5 1/2\"", 5.5), ("1' 5 1/2\"", 17.5), ("2,5'", 30.0)]
        {
            assert!((M.parse(s).unwrap() - inches * 0.0254).abs() < 1e-12, "{s}");
        }
        for s in ["'", "\"", "x'", "1/0\"", "3'-6\"", "3'6'", "6\"3"] {
            assert_eq!(M.parse(s), None, "{s}");
        }
    }

    #[test]
    fn coordinates() {
        assert_eq!(M.parse_coordinates("[1,2.5,-3]"), Some(At([1.0, 2.5, -3.0])));
        assert_eq!(M.parse_coordinates("<1,5;20cm;0"), Some(By([1.5, 0.2, 0.0])));
        for s in ["1,2,3", "[1,2]", "[1,2,3,4]", "[a,b,c]", "[", "[1,2,3>"] {
            assert_eq!(M.parse_coordinates(s), None, "{s}");
        }
    }
}
