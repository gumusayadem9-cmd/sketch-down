//! Sun and shadows.

use crate::app::App;
use crate::app::ui::side::{Section, percent};
use crate::sun::{day_of_year, month_day};
use eframe::egui::{DragValue, Slider, Ui};

pub static SECTION: Section = Section { tr: "Gölgeler", en: "Shadows", visible: |_| true, show };

const MONTHS: [[&str; 12]; 2] = [
    ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"],
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

fn date_text(day: f64, turkish: bool) -> String {
    let (m, d) = month_day(day as u16);
    format!("{d} {}", MONTHS[!turkish as usize][m as usize - 1])
}
/// "21 Haziran", "21 haz", "21.6" or "21/6".
fn parse_date(s: &str) -> Option<f64> {
    let s = s.trim().to_lowercase();
    let (d, m) = s.split_once([' ', '.', '/', '-'])?;
    let (d, m): (u32, &str) = (d.trim().parse().ok()?, m.trim());
    let named = || {
        let found = |names: &[&str; 12]| names.iter().map(|n| n.to_lowercase()).position(|n| n.starts_with(m) || m.starts_with(&n));
        (m.chars().count() >= 3).then(|| MONTHS.iter().find_map(found))?.map(|i| i as u32 + 1)
    };
    let m = m.parse().ok().or_else(named).filter(|m| (1..=12).contains(m))?;
    (1..=31).contains(&d).then(|| day_of_year(m, d) as f64)
}
fn parse_time(s: &str) -> Option<f64> {
    let (h, m) = s.trim().split_once([':', '.']).unwrap_or((s.trim(), "0"));
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h * 60 + m) as f64)
}

fn show(app: &mut App, ui: &mut Ui) {
    let turkish = app.turkish;
    let t = |tr, en| if turkish { tr } else { en };
    let s = &mut app.look.shadows;
    ui.checkbox(&mut s.on, t("Gölgeleri göster", "Show shadows"));
    ui.checkbox(&mut s.sun_shading, t("Gölge kapalıyken de güneşle aydınlat", "Sun shading without shadows"));
    let time = Slider::new(&mut s.minutes, 0..=1439)
        .custom_formatter(|m, _| format!("{:02}:{:02}", m as u32 / 60, m as u32 % 60))
        .custom_parser(parse_time);
    ui.add(time.text(t("saat", "time")));
    let date = Slider::new(&mut s.day, 1..=365)
        .custom_formatter(move |d, _| date_text(d, turkish))
        .custom_parser(parse_date);
    ui.add(date.text(t("gün", "date")));
    ui.horizontal(|ui| {
        ui.label("UTC");
        ui.add(DragValue::new(&mut s.utc).range(-12.0..=14.0).speed(0.05).custom_formatter(|v, _| {
            format!("{}{}:{:02}", if v < 0.0 { "-" } else { "+" }, v.abs() as u32, (v.abs() * 60.0).round() as u32 % 60)
        }).custom_parser(|v| {
            let v = v.trim().trim_start_matches('+');
            let Some((h, m)) = v.split_once(':') else { return v.replace(',', ".").parse().ok() };
            let (h, m): (f64, f64) = (h.parse().ok()?, m.parse().ok()?);
            Some(h + if v.starts_with('-') { -m } else { m } / 60.0)
        }));
        s.utc = (s.utc * 4.0).round() / 4.0;
    });
    let degrees = |v, r: std::ops::RangeInclusive<f64>| DragValue::new(v).range(r).speed(0.1).max_decimals(3).suffix("°");
    eframe::egui::Grid::new("place").num_columns(2).show(ui, |ui| {
        ui.label(t("Enlem", "Latitude"));
        ui.add(degrees(&mut s.latitude, -90.0..=90.0));
        ui.end_row();
        ui.label(t("Boylam", "Longitude"));
        ui.add(degrees(&mut s.longitude, -180.0..=180.0));
        ui.end_row();
        ui.label(t("Kuzey açısı", "North angle"));
        ui.add(degrees(&mut s.north, -180.0..=180.0)).on_hover_text(t(
            "Yeşil eksenin gerçek kuzeyden saat yönünde sapması",
            "How far the green axis is turned clockwise from true north",
        ));
        ui.end_row();
    });
    ui.add(percent(&mut s.light, 0.0..=100.0, t("ışık", "light")));
    ui.add(percent(&mut s.dark, 0.0..=100.0, t("karanlık", "dark")));
    ui.horizontal(|ui| {
        ui.checkbox(&mut s.on_faces, t("Yüzeylerde", "On faces"));
        ui.checkbox(&mut s.on_ground, t("Zeminde", "On ground"));
    });
    let sun = s.sun();
    if sun.altitude > 0.0 {
        ui.weak(format!("{} {:.1}° · {} {:.0}°", t("Güneş: yükseklik", "Sun: altitude"), sun.altitude, t("yön", "bearing"), sun.azimuth));
    } else {
        ui.weak(t("Güneş ufkun altında", "The sun is below the horizon"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times() {
        assert_eq!(parse_date("21 Haziran"), Some(172.0));
        assert_eq!(parse_date("21 jun"), Some(172.0));
        assert_eq!(parse_date("21 June"), Some(172.0));
        assert_eq!(parse_date("15 september"), Some(258.0));
        assert_eq!(parse_date("21.6"), Some(172.0));
        assert_eq!(parse_date("40.6"), None);
        assert_eq!(parse_date("3 x"), None);
        assert_eq!(parse_date(""), None);
        for d in 1..=365 {
            for tr in [true, false] {
                assert_eq!(parse_date(&date_text(d as f64, tr)), Some(d as f64));
            }
        }
        assert_eq!(parse_time("15:30"), Some(930.0));
        assert_eq!(parse_time("7"), Some(420.0));
        assert_eq!(parse_time("24:00"), None);
    }
}
