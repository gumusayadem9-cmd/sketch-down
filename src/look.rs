//! How the model is shown: face and edge style, colours, shadows and fog. Plain data; `gl` draws it.

use crate::sun::{Sun, day_of_year, month_day};
use glam::DVec3;
use crate::section::SectionLook;
use serde::{Deserialize, Deserializer, Serialize};

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum FaceStyle {
    Wireframe,
    /// Faces in the background's colour: only edges show.
    HiddenLine,
    /// Materials in their average colour, without pictures.
    Shaded,
    Textured,
    /// Front and back colours only, whatever the paint.
    Monochrome,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub face: FaceStyle,
    pub xray: bool,
    /// Edges behind faces are dashed.
    pub back_edges: bool,
    pub edges: bool,
    /// Outlines, including the silhouettes of smooth surfaces, are thicker.
    pub profiles: bool,
    pub profile_width: f32,
    /// Nearer edges are thicker.
    pub depth_cue: bool,
    /// Edges run on past their ends.
    pub extensions: bool,
    pub extension: f32,
    /// Edges have thick ends.
    pub endpoints: bool,
    /// Edges are gone over several times with an unsteady hand.
    pub jitter: bool,
    /// Edges along an axis have its colour.
    pub by_axis: bool,
    pub front: Rgb,
    pub back: Rgb,
    pub edge: Rgb,
    pub background: Rgb,
    pub sky_on: bool,
    pub sky: Rgb,
    pub ground_on: bool,
    pub ground: Rgb,
}

impl Style {
    /// Things behind faces are visible, so they can be picked and snapped to.
    pub fn sees_through(&self) -> bool {
        self.xray || self.back_edges || self.face == FaceStyle::Wireframe
    }
}

const STANDARD: Style = Style {
    face: FaceStyle::Textured,
    xray: false,
    back_edges: false,
    edges: true,
    profiles: true,
    profile_width: 2.0,
    depth_cue: false,
    extensions: false,
    extension: 4.0,
    endpoints: false,
    jitter: false,
    by_axis: false,
    front: [252, 252, 250],
    back: [165, 180, 192],
    edge: [20, 20, 22],
    background: [206, 206, 203],
    sky_on: true,
    sky: [188, 206, 222],
    ground_on: false,
    ground: [204, 201, 180],
};

/// How often an edge is drawn with an unsteady hand, and how far it strays, in points.
pub const STROKES: u32 = 3;
pub const STRAY: f32 = 1.6;

/// A style kept in a document.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Named {
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub style: Style,
}

impl Default for Style {
    fn default() -> Self {
        STANDARD
    }
}

/// Our own ready-made styles, as (Turkish name, English name, style).
pub const PRESETS: [(&str, &str, Style); 6] = [
    ("Standart", "Standard", STANDARD),
    (
        "Pafta",
        "Sheet",
        Style {
            face: FaceStyle::HiddenLine,
            background: [255, 255, 255],
            sky_on: false,
            edge: [0, 0, 0],
            ..STANDARD
        },
    ),
    (
        "Ozalit",
        "Blueprint",
        Style {
            face: FaceStyle::HiddenLine,
            background: [28, 62, 112],
            sky_on: false,
            edge: [226, 236, 248],
            ..STANDARD
        },
    ),
    (
        "Karton Maket",
        "Card Model",
        Style {
            face: FaceStyle::Monochrome,
            profile_width: 1.5,
            front: [246, 238, 222],
            back: [205, 186, 158],
            edge: [112, 96, 78],
            background: [226, 221, 212],
            sky: [214, 222, 226],
            ground_on: true,
            ground: [206, 198, 184],
            ..STANDARD
        },
    ),
    (
        "Karalama",
        "Rough Draft",
        Style {
            extensions: true,
            depth_cue: true,
            extension: 5.0,
            jitter: true,
            front: [255, 254, 248],
            background: [244, 240, 228],
            sky_on: false,
            edge: [46, 42, 40],
            ..STANDARD
        },
    ),
    (
        "Gece",
        "Night",
        Style {
            front: [188, 194, 204],
            back: [104, 122, 150],
            edge: [10, 12, 16],
            background: [44, 48, 56],
            sky: [24, 30, 46],
            ground_on: true,
            ground: [54, 56, 58],
            ..STANDARD
        },
    ),
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Shadows {
    pub on: bool,
    /// Shades faces by the sun even while no shadows are cast.
    pub sun_shading: bool,
    pub on_faces: bool,
    pub on_ground: bool,
    /// Brightness of sunlight and of what it does not reach, 0 to 1.
    pub light: f32,
    pub dark: f32,
    /// 1 to 365. The year hardly matters, so there is none.
    pub day: u16,
    /// Local clock time.
    pub minutes: u16,
    pub utc: f64,
    pub latitude: f64,
    pub longitude: f64,
    /// Degrees from true north to the model's +Y, clockwise.
    pub north: f64,
}

impl Default for Shadows {
    fn default() -> Self {
        Self {
            on: false,
            sun_shading: false,
            on_faces: true,
            on_ground: true,
            light: 0.8,
            dark: 0.45,
            day: day_of_year(9, 15),
            minutes: 15 * 60 + 30,
            // Ankara.
            utc: 3.0,
            latitude: 39.93,
            longitude: 32.86,
            north: 0.0,
        }
    }
}

impl Shadows {
    pub fn sun(&self) -> Sun {
        let (m, d) = month_day(self.day);
        Sun::at((2025, m, d), self.minutes as f64 / 60.0, self.utc, self.latitude, self.longitude)
    }
    pub fn direction(&self) -> DVec3 {
        self.sun().direction(self.north)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Fog {
    pub on: bool,
    /// Where it begins and where it hides everything: 0 is the near side of the model, 1 its far side.
    pub start: f32,
    pub end: f32,
    /// `None`: the background's colour.
    pub color: Option<Rgb>,
}

impl Default for Fog {
    fn default() -> Self {
        Self { on: false, start: 0.0, end: 1.2, color: None }
    }
}

/// Everything a scene remembers besides its camera. A part that cannot be read
/// falls back to its default instead of making the whole file unreadable.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    #[serde(deserialize_with = "lenient")]
    pub style: Style,
    #[serde(deserialize_with = "lenient")]
    pub shadows: Shadows,
    #[serde(deserialize_with = "lenient")]
    pub fog: Fog,
    #[serde(deserialize_with = "lenient")]
    pub sections: SectionLook,
}

/// Reads anything, giving the default for what does not fit.
pub fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_parts_fall_back() {
        let s = r#"{"style":{"face":"Hologram"},"shadows":{"on":true,"day":172,"new":1},"fog":7}"#;
        let l: Look = serde_json::from_str(s).unwrap();
        assert_eq!(l.style, Style::default());
        assert!(l.shadows.on && l.shadows.day == 172 && l.shadows.dark == 0.45);
        assert_eq!(l.fog, Fog::default());
        let back: Look = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn default_sun_is_up() {
        let d = Shadows::default().direction();
        assert!(d.z > 0.3 && d.x < 0.0 && d.y < 0.0, "afternoon sun in the south-west: {d}");
    }
}
