//! What is remembered from one run to the next, in the platform's configuration directory.
//! A missing or damaged file, or a damaged entry, simply means the defaults.

use crate::look::Style;
use crate::units::{Unit, Units};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub turkish: bool,
    /// For new documents; a file brings its own.
    pub unit: Units,
    /// For new documents; a file brings its own.
    pub style: Style,
    pub axes: bool,
    pub grid: bool,
    pub window: [f32; 2],
    pub maximized: bool,
    pub side_width: f32,
    /// English names of the side panel's sections that were switched off.
    pub hidden_panels: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            turkish: true,
            unit: Units::default(),
            style: Style::default(),
            axes: true,
            grid: false,
            window: [1280.0, 800.0],
            maximized: false,
            side_width: 220.0,
            hidden_panels: vec![],
        }
    }
}

pub const SIDE_WIDTH: std::ops::RangeInclusive<f32> = 180.0..=440.0;

fn file() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        // The specification says to ignore a relative path.
        var("XDG_CONFIG_HOME").filter(|p| p.is_absolute()).or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    Some(dir?.join("sketch-down").join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        Self::from_json(&text)
    }
    /// Failure is not worth interrupting anyone for.
    pub fn save(&self) {
        let Some(f) = file() else { return };
        let tmp = f.with_extension(format!("{}.tmp", std::process::id()));
        let done = f
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&tmp, self.to_json()))
            .and_then(|()| std::fs::rename(&tmp, &f));
        if let Err(e) = done {
            eprintln!("settings not saved: {e}");
        }
    }

    fn to_json(&self) -> String {
        let v = json!({
            "language": if self.turkish { "tr" } else { "en" },
            "units": self.unit,
            "style": self.style,
            "axes": self.axes,
            "grid": self.grid,
            "window": self.window,
            "maximized": self.maximized,
            "side_width": self.side_width,
            "hidden_panels": self.hidden_panels,
        });
        format!("{v:#}")
    }
    fn from_json(s: &str) -> Self {
        let v: Value = serde_json::from_str(s).unwrap_or_default();
        let mut r = Self::default();
        fn read<T: serde::de::DeserializeOwned>(v: &Value, name: &str, to: &mut T) {
            if let Some(x) = v.get(name).and_then(|x| T::deserialize(x).ok()) {
                *to = x;
            }
        }
        r.turkish = v["language"] != "en";
        // Older versions only knew the unit.
        if let Some(u) = Unit::ALL.into_iter().find(|u| v["unit"] == u.name()) {
            r.unit = Units::of(u);
        }
        read(&v, "units", &mut r.unit);
        r.unit = r.unit.checked();
        read(&v, "style", &mut r.style);
        read(&v, "axes", &mut r.axes);
        read(&v, "grid", &mut r.grid);
        read(&v, "window", &mut r.window);
        read(&v, "maximized", &mut r.maximized);
        read(&v, "side_width", &mut r.side_width);
        read(&v, "hidden_panels", &mut r.hidden_panels);
        // Sizes from a much larger or a broken screen.
        r.window = [r.window[0].clamp(720.0, 8000.0), r.window[1].clamp(480.0, 6000.0)];
        r.side_width = r.side_width.clamp(*SIDE_WIDTH.start(), *SIDE_WIDTH.end());
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Settings { turkish: false, unit: Units::of(Unit::Mm), grid: true, side_width: 300.0, ..Settings::default() };
        s.style.xray = true;
        s.hidden_panels = vec!["Fog".into()];
        assert_eq!(Settings::from_json(&s.to_json()), s);
    }

    #[test]
    fn damage_is_tolerated() {
        for s in ["", "{", "null", "[1,2]", "7", "{\"unit\":5,\"window\":\"big\",\"style\":{\"front\":[1]}}"] {
            assert_eq!(Settings::from_json(s), Settings::default(), "{s}");
        }
        let s = Settings::from_json(r#"{"unit":"cm","window":[1e30,-4],"side_width":1,"grid":"yes"}"#);
        assert_eq!((s.unit, s.window, s.side_width, s.grid), (Units::of(Unit::Cm), [8000.0, 480.0], 180.0, false));
    }
}
