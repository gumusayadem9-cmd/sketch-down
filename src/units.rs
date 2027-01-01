//! Length and angle parsing and formatting. Lengths are metres internally.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    M,
    Cm,
    Mm,
    Ft,
    In,
}

impl Unit {
    pub const ALL: [Unit; 5] = [Unit::M, Unit::Cm, Unit::Mm, Unit::Ft, Unit::In];

    pub fn name(self) -> &'static str {
        match self {
            Unit::M => "m",
            Unit::Cm => "cm",
            Unit::Mm => "mm",
            Unit::Ft => "ft",
            Unit::In => "in",
        }
    }
    /// Metres.
    pub fn scale(self) -> f64 {
        match self {
            Unit::M => 1.0,
            Unit::Cm => 0.01,
            Unit::Mm => 0.001,
            Unit::Ft => 0.3048,
            Unit::In => 0.0254,
        }
    }
    /// Decimals shown until the user asks for others.
    pub fn usual_digits(self) -> u8 {
        match self {
            Unit::M => 3,
            Unit::Cm => 1,
            Unit::Mm => 0,
            Unit::Ft | Unit::In => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// `2.50 m`
    #[default]
    Decimal,
    /// `8' 2 1/2"`
    Architectural,
    /// `8.21'`
    Engineering,
    /// `98 1/2"`
    Fractional,
}

/// How lengths and angles are shown and read, and the steps the pointer moves in.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Units {
    /// Only for decimals; the other formats have units of their own.
    pub unit: Unit,
    pub format: Format,
    /// Decimals, or for fractions the power of two that they are parts of: 4 for sixteenths.
    pub digits: u8,
    pub snap_length: bool,
    /// In metres.
    pub length_step: f64,
    pub snap_angle: bool,
    /// In degrees.
    pub angle_step: f64,
    pub angle_digits: u8,
    /// Decimal comma. Follows the language.
    #[serde(skip)]
    pub comma: bool,
}

impl Default for Units {
    fn default() -> Self {
        Self::of(Unit::M)
    }
}

/// Most decimals, and the finest fraction: 1/64.
pub const MOST_DIGITS: u8 = 6;

impl Units {
    /// The usual precision and step of a format.
    pub fn settle(mut self) -> Self {
        self.digits = match self.format {
            Format::Decimal => self.unit.usual_digits(),
            Format::Engineering => 2,
            Format::Architectural | Format::Fractional => 4,
        };
        if !self.snap_length {
            self.length_step = match self.base() {
                Unit::M | Unit::Cm => 0.01,
                Unit::Mm => 0.001,
                Unit::Ft | Unit::In => Unit::In.scale() / 4.0,
            };
        }
        self
    }
    /// What a number of `base` units is in metres.
    pub fn metres(self, v: f64) -> f64 {
        v * self.base().scale()
    }
    pub fn of(unit: Unit) -> Self {
        Self {
            unit,
            format: Format::Decimal,
            digits: unit.usual_digits(),
            snap_length: false,
            length_step: 0.01,
            snap_angle: true,
            angle_step: 15.0,
            angle_digits: 1,
            comma: false,
        }
    }
    /// Makes what was read from a file safe to use.
    pub fn checked(mut self) -> Self {
        (self.digits, self.angle_digits) = (self.digits.min(MOST_DIGITS), self.angle_digits.min(3));
        if !(1e-5..=1e3).contains(&self.length_step) {
            self.length_step = 0.01;
        }
        if !(0.1..=90.0).contains(&self.angle_step) {
            self.angle_step = 15.0;
        }
        self
    }
    /// What a number without a unit is in.
    pub fn base(self) -> Unit {
        match self.format {
            Format::Decimal => self.unit,
            Format::Engineering => Unit::Ft,
            Format::Architectural | Format::Fractional => Unit::In,
        }
    }
    fn number(self, v: f64, digits: u8) -> String {
        // No "-0.00".
        let v = if v.abs() < 0.5 * 0.1f64.powi(digits as i32) { 0.0 } else { v };
        let s = format!("{v:.*}", digits as usize);
        if self.comma { s.replace('.', ",") } else { s }
    }
    pub fn fmt(self, v: f64) -> String {
        match self.format {
            Format::Decimal => format!("{} {}", self.number(v / self.unit.scale(), self.digits), self.unit.name()),
            Format::Engineering => format!("{}'", self.number(v / Unit::Ft.scale(), self.digits)),
            Format::Architectural | Format::Fractional => self.fraction(v),
        }
    }
    fn fraction(self, v: f64) -> String {
        let parts = 1u64 << self.digits;
        let n = (v.abs() / Unit::In.scale() * parts as f64).round() as u64;
        let (mut inches, rest) = (n / parts, n % parts);
        let mut s = if v < 0.0 && n > 0 { "-".to_owned() } else { String::new() };
        if self.format == Format::Architectural && inches >= 12 {
            s += &format!("{}'", inches / 12);
            inches %= 12;
            if inches == 0 && rest == 0 {
                return s;
            }
            s.push(' ');
        }
        if inches > 0 || rest == 0 {
            s += &inches.to_string();
        }
        if rest > 0 {
            let k = rest.trailing_zeros().min(self.digits as u32);
            s += &format!("{}{}/{}", if inches > 0 { " " } else { "" }, rest >> k, parts >> k);
        }
        s + "\""
    }
    /// An area given in square metres. Large ones are easier to grasp in metres or feet.
    pub fn area(self, v: f64) -> String {
        let (u, name) = self.broad();
        format!("{} {name}²", self.number(v / (u * u), 2))
    }
    /// A volume given in cubic metres.
    pub fn volume(self, v: f64) -> String {
        let (u, name) = self.broad();
        format!("{} {name}³", self.number(v / (u * u * u), 3))
    }
    fn broad(self) -> (f64, &'static str) {
        match self.base() {
            Unit::Ft | Unit::In => (Unit::Ft.scale(), "ft"),
            Unit::M => (1.0, "m"),
            Unit::Cm | Unit::Mm => (Unit::Cm.scale(), "cm"),
        }
    }
    /// An angle given in radians.
    pub fn angle(self, a: f64) -> String {
        format!("{}°", self.number(a.to_degrees(), self.angle_digits))
    }
    /// A length brought to the step the pointer moves in, if there is one.
    pub fn round(self, v: f64) -> f64 {
        if self.snap_length { (v / self.length_step).round() * self.length_step } else { v }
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
        } else if let Some(n) = s.strip_suffix("ft") {
            (n, Unit::Ft)
        } else if let Some(n) = s.strip_suffix("in") {
            (n, Unit::In)
        } else {
            (&s[..], self.base())
        };
        // Only inches are ever given in fractions.
        if unit == Unit::In && num.contains(['/', ' ']) {
            return imperial(&format!("{num}\""));
        }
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
    use super::{Format, Unit, Units};

    const M: Units = Units {
        unit: Unit::M,
        format: Format::Decimal,
        digits: 3,
        snap_length: false,
        length_step: 0.01,
        snap_angle: false,
        angle_step: 15.0,
        angle_digits: 1,
        comma: false,
    };

    #[test]
    fn parsing() {
        assert_eq!(M.parse("2,5"), Some(2.5));
        assert_eq!(M.parse("250cm"), Some(2.5));
        let cm = Units::of(Unit::Cm);
        assert_eq!(cm.parse("50"), Some(0.5));
        assert_eq!(cm.parse("2 m"), Some(2.0));
        assert_eq!(M.parse("10 in"), Some(0.254));
        assert_eq!(M.parse("2ft"), Some(0.6096));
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

    #[test]
    fn metric_output() {
        assert_eq!(M.fmt(2.5), "2.500 m");
        assert_eq!(Units { comma: true, ..M }.fmt(-2.5), "-2,500 m");
        assert_eq!(Units { digits: 1, ..M }.fmt(-0.01), "0.0 m");
        assert_eq!(Units::of(Unit::Mm).fmt(0.0127), "13 mm");
        assert_eq!(Units::of(Unit::Mm).area(0.01), "100.00 cm²");
        assert_eq!(Units::of(Unit::Ft).volume(0.3048f64.powi(3)), "1.000 ft³");
        assert_eq!(M.angle(std::f64::consts::FRAC_PI_4), "45.0°");
    }

    #[test]
    fn feet_and_inches_output() {
        let inch = 0.0254;
        let arch = Units { format: Format::Architectural, digits: 4, ..M };
        for (v, s) in [
            (42.5, "3' 6 1/2\""), (36.0, "3'"), (0.0, "0\""), (11.99, "1'"), (5.0, "5\""), (0.75, "3/4\""),
            (12.0625, "1' 1/16\""), (-18.0, "-1' 6\""),
        ] {
            assert_eq!(arch.fmt(v * inch), s);
            if v != 11.99 {
                assert!((arch.parse(s).unwrap() - v * inch).abs() < 1e-9, "{s}");
            }
        }
        let frac = Units { format: Format::Fractional, digits: 3, ..M };
        assert_eq!(frac.fmt(42.5 * inch), "42 1/2\"");
        assert_eq!(frac.parse("5 1/2"), Some(5.5 * inch));
        let eng = Units { format: Format::Engineering, digits: 2, ..M };
        assert_eq!(eng.fmt(42.0 * inch), "3.50'");
        assert_eq!(eng.parse("3.5"), Some(3.5 * 0.3048));
    }

    #[test]
    fn steps() {
        let u = Units { snap_length: true, length_step: 0.25, ..M };
        assert_eq!((u.round(1.1), u.round(1.13), M.round(1.1)), (1.0, 1.25, 1.1));
        let bad = Units { digits: 200, length_step: f64::NAN, angle_step: 0.0, ..M }.checked();
        assert_eq!((bad.digits, bad.length_step, bad.angle_step), (6, 0.01, 15.0));
    }
}
