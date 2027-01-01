//! Ready-made materials. The pictures are computed here; nothing comes from a library.

use super::{Id, Material, Picture, Texture};
use crate::look::Rgb;
use std::sync::{Arc, OnceLock};

/// The ready-made ones are numbered from 1; random numbers start behind this.
pub const LAST: Id = 1000;

const SIDE: u32 = 256;

/// Repeatable noise in 0..1, wrapping round every `SIDE` pixels so that copies join without a seam.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let n = SIDE as i32;
    let mut h = (x.rem_euclid(n) as u32).wrapping_mul(0x9E37_79B1) ^ (y.rem_euclid(n) as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}
/// Smooth noise with cells of `w` × `h` pixels, which must divide `SIDE`.
fn cloud(x: i32, y: i32, w: i32, h: i32, seed: u32) -> f32 {
    let (i, j) = (x.div_euclid(w), y.div_euclid(h));
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (s(x.rem_euclid(w) as f32 / w as f32), s(y.rem_euclid(h) as f32 / h as f32));
    let n = SIDE as i32;
    let at = |i: i32, j: i32| hash(i.rem_euclid(n / w), j.rem_euclid(n / h), seed);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(at(i, j), at(i + 1, j), fx), mix(at(i, j + 1), at(i + 1, j + 1), fx), fy)
}
fn shade(c: Rgb, k: f32) -> Rgb {
    c.map(|x| (x as f32 * k).clamp(0.0, 255.0) as u8)
}

fn brick(x: i32, y: i32) -> Rgb {
    let (row, h) = (y / 32, y % 32);
    let x = x + (row % 2) * 32;
    if h < 3 || x % 64 < 3 {
        return shade([196, 190, 180], 0.94 + 0.1 * hash(x, y, 1));
    }
    shade([166, 82, 62], 0.84 + 0.24 * hash((x / 64) % 4, row, 2) + 0.1 * cloud(x, y, 8, 8, 3) - 0.05)
}
fn tile(x: i32, y: i32) -> Rgb {
    if x % 128 < 3 || y % 128 < 3 {
        return [150, 150, 148];
    }
    shade([226, 226, 220], 0.96 + 0.04 * hash(x / 128, y / 128, 4) + 0.03 * cloud(x, y, 32, 32, 5))
}
fn planks(x: i32, y: i32) -> Rgb {
    let board = y / 64;
    if y % 64 < 2 || (x + board * 100) % 256 < 2 {
        return [92, 62, 38];
    }
    let grain = 0.55 * cloud(x, y * 4, 128, 8, 6 + board as u32) + 0.45 * cloud(x, y, 64, 4, 20 + board as u32);
    shade([178, 130, 84], 0.78 + 0.1 * hash(board, 0, 7) + 0.28 * grain)
}
fn checker(x: i32, y: i32) -> Rgb {
    if (x / 128 + y / 128) % 2 == 0 { [236, 236, 232] } else { [58, 60, 64] }
}
fn concrete(x: i32, y: i32) -> Rgb {
    let k = 0.88 + 0.09 * cloud(x, y, 64, 64, 8) + 0.06 * cloud(x, y, 16, 16, 9) + 0.06 * hash(x, y, 10);
    shade([176, 175, 170], k)
}
fn grass(x: i32, y: i32) -> Rgb {
    let k = 0.62 + 0.3 * cloud(x, y, 32, 32, 11) + 0.25 * cloud(x, y, 2, 4, 12) + 0.15 * hash(x, y, 13);
    shade([112, 142, 66], k)
}
fn roof(x: i32, y: i32) -> Rgb {
    let (row, h) = (y / 64, y % 64);
    let x = x + (row % 2) * 16;
    let across = (x % 32) as f32 / 32.0;
    let round = (across * std::f32::consts::PI).sin();
    // The course above throws its shadow on this one.
    let under = if h < 8 { 0.62 } else { 1.0 };
    shade([184, 92, 62], under * (0.55 + 0.45 * round) * (0.92 + 0.16 * hash((x / 32) % 8, row, 14)))
}

type Pattern = fn(i32, i32) -> Rgb;

/// Turkish and English name, pattern, and width of the picture in metres.
const PATTERNS: [(&str, &str, Pattern, f64); 7] = [
    ("Tuğla", "Brick", brick, 1.0),
    ("Karo", "Tiles", tile, 0.6),
    ("Ahşap", "Wood planks", planks, 0.8),
    ("Kiremit", "Roof tiles", roof, 1.6),
    ("Beton", "Concrete", concrete, 2.0),
    ("Çim", "Grass", grass, 1.5),
    ("Dama", "Chequered", checker, 1.0),
];
/// Plain ones that can be seen through.
const CLEAR: [(&str, &str, Rgb, u8); 2] = [("Cam", "Glass", [176, 212, 224], 90), ("Su", "Water", [70, 130, 160], 170)];

/// With Turkish names; see `name`.
pub fn all() -> &'static [Arc<Material>] {
    static ALL: OnceLock<Vec<Arc<Material>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let pictures = PATTERNS.iter().filter_map(|&(tr, en, pattern, width)| {
            // Rows run from the top of the picture, patterns from the bottom.
            let px = |i: u32| ((i % SIDE) as i32, (SIDE - 1 - i / SIDE) as i32);
            let rgba = (0..SIDE * SIDE).flat_map(|i| {
                let (x, y) = px(i);
                let [r, g, b] = pattern(x, y);
                [r, g, b, 255]
            });
            let image = Picture::from_pixels(&en.to_lowercase(), SIDE, SIDE, rgba.collect())?;
            Some((tr, image.average, 255, Some(Texture::new(Arc::new(image), width))))
        });
        let plain = CLEAR.iter().map(|&(tr, _, color, alpha)| (tr, color, alpha, None));
        let made = |(i, (name, color, alpha, texture)): (usize, (&str, Rgb, u8, Option<Texture>))| {
            Arc::new(Material { id: i as Id + 1, name: name.into(), color, alpha, texture })
        };
        pictures.chain(plain).enumerate().map(made).collect()
    })
}
pub fn get(id: Id) -> Option<&'static Arc<Material>> {
    all().iter().find(|m| m.id == id)
}
/// The name in the other language.
pub fn english(id: Id) -> Option<&'static str> {
    let names = PATTERNS.iter().map(|p| p.1).chain(CLEAR.iter().map(|c| c.1));
    names.enumerate().find(|(i, _)| *i as Id + 1 == id).map(|x| x.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_pictures_repeat_without_a_seam() {
        assert_eq!(all().len(), PATTERNS.len() + CLEAR.len());
        for (name, _, f, _) in PATTERNS {
            let n = SIDE as i32;
            let step = |a: Rgb, b: Rgb| (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum::<i32>() as f64;
            // No greater jump across the border than is usual between two rows or columns inside.
            let across = |x: i32| (0..n).map(|y| step(f(x, y), f((x + 1) % n, y))).sum::<f64>();
            let up = |y: i32| (0..n).map(|x| step(f(x, y), f(x, (y + 1) % n))).sum::<f64>();
            let most = |g: &dyn Fn(i32) -> f64| (0..n - 1).map(g).fold(0.0, f64::max) * 1.3 + 1.0;
            assert!(across(n - 1) <= most(&across) && up(n - 1) <= most(&up), "{name}");
        }
        assert_eq!(english(1), Some("Brick"));
        assert_eq!(english(9), Some("Water"));
        assert!(get(1).is_some() && get(10).is_none());
    }
}
