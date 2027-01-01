//! A picture for a material, kept in its compressed form. It may come from anywhere, so
//! everything about it is checked and bounded before use.

use crate::look::Rgb;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize, Serializer};
use std::io::Cursor;

/// Larger files are refused, larger pictures shrunk.
pub const MOST_BYTES: usize = 64 << 20;
const MOST_SIDE: u32 = 16384;
const KEEP_SIDE: u32 = 2048;

#[derive(Debug)]
pub struct Picture {
    /// A bare file name.
    pub name: String,
    /// PNG or JPEG.
    pub bytes: Vec<u8>,
    pub size: [u32; 2],
    pub average: Rgb,
    /// Something can be seen through it.
    pub clear: bool,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    TooLarge,
    /// Neither PNG nor JPEG, or damaged.
    Unreadable,
}

fn decode(bytes: &[u8]) -> Result<(DynamicImage, ImageFormat), Refused> {
    if bytes.len() > MOST_BYTES {
        return Err(Refused::TooLarge);
    }
    let format = image::guess_format(bytes).map_err(|_| Refused::Unreadable)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err(Refused::Unreadable);
    }
    let mut r = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MOST_SIDE), Some(MOST_SIDE));
    limits.max_alloc = Some(1 << 30);
    r.limits(limits);
    let image = r.decode().map_err(|e| if matches!(e, image::ImageError::Limits(_)) { Refused::TooLarge } else { Refused::Unreadable })?;
    if image.width() == 0 || image.height() == 0 { Err(Refused::Unreadable) } else { Ok((image, format)) }
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Option<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    image.write_to(&mut out, format).ok()?;
    Some(out.into_inner())
}

/// The last part of a path in either system's style, without anything that could leave a directory.
pub fn bare_name(path: &str) -> String {
    let last = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let ok = |c: &char| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|');
    let name: String = last.chars().filter(ok).take(100).collect();
    let name = name.trim().trim_start_matches('.').to_owned();
    if name.is_empty() { "picture".into() } else { name }
}

impl Picture {
    pub fn new(name: &str, bytes: Vec<u8>) -> Result<Self, Refused> {
        let (image, mut format) = decode(&bytes)?;
        let (image, bytes) = if image.width().max(image.height()) > KEEP_SIDE {
            let small = image.resize(KEEP_SIDE, KEEP_SIDE, FilterType::Triangle);
            let small = if format == ImageFormat::Jpeg { DynamicImage::ImageRgb8(small.to_rgb8()) } else { small };
            let bytes = encode(&small, format).ok_or(Refused::Unreadable)?;
            (small, bytes)
        } else {
            (image, bytes)
        };
        if bytes.starts_with(b"\x89PNG") {
            format = ImageFormat::Png;
        }
        let px = image.to_rgba8();
        let n = px.pixels().len() as u64;
        let (mut sum, mut weight, mut clear) = ([0u64; 3], 0u64, 0u64);
        for p in px.pixels() {
            let a = p[3] as u64;
            (0..3).for_each(|i| sum[i] += p[i] as u64 * a);
            weight += a;
            clear += (a < 250) as u64;
        }
        let stem = bare_name(name);
        let stem = stem.rsplit_once('.').map_or(&stem[..], |x| x.0);
        let name = format!("{stem}.{}", if format == ImageFormat::Png { "png" } else { "jpg" });
        Ok(Self {
            name,
            bytes,
            size: [image.width(), image.height()],
            average: sum.map(|s| (s / weight.max(1)) as u8),
            // A few stray pixels are not worth the slower way of drawing.
            clear: clear * 1000 > n,
        })
    }
    /// From raw pixels, four bytes each.
    pub fn from_pixels(name: &str, w: u32, h: u32, rgba: Vec<u8>) -> Option<Self> {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, rgba)?);
        let solid = !image.as_rgba8()?.pixels().any(|p| p[3] < 255);
        let image = if solid { DynamicImage::ImageRgb8(image.to_rgb8()) } else { image };
        Self::new(name, encode(&image, ImageFormat::Png)?).ok()
    }
    /// Stretched to a square of this many pixels, four bytes each, the top row first.
    pub fn pixels(&self, w: u32, h: u32) -> Option<Vec<u8>> {
        let (image, _) = decode(&self.bytes).ok()?;
        let image = if (image.width(), image.height()) == (w, h) { image } else { image.resize_exact(w, h, FilterType::Triangle) };
        Some(image.to_rgba8().into_raw())
    }
    pub fn is_png(&self) -> bool {
        self.bytes.starts_with(b"\x89PNG")
    }
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        File { name: self.name.clone(), data: to_base64(&self.bytes) }.serialize(s)
    }
}

#[derive(Serialize, Deserialize)]
pub struct File {
    name: String,
    data: String,
}

impl File {
    pub fn open(self) -> Result<Picture, Refused> {
        Picture::new(&self.name, from_base64(&self.data).ok_or(Refused::Unreadable)?)
    }
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn to_base64(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | c.get(i).copied().unwrap_or(0) as u32);
        for i in 0..4 {
            out.push(if i <= c.len() { DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}
pub fn from_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut n, mut bits) = (0u32, 0);
    for b in s.trim_end_matches('=').bytes().filter(|b| !b.is_ascii_whitespace()) {
        let d = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        (n, bits) = (n << 6 | d as u32, bits + 6);
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for (raw, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(to_base64(raw.as_bytes()), text);
            assert_eq!(from_base64(text).unwrap(), raw.as_bytes());
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(from_base64(&to_base64(&all)).unwrap(), all);
        assert!(from_base64("a*b").is_none());
    }

    #[test]
    fn names_cannot_leave_their_directory() {
        for (from, to) in [
            ("../../etc/passwd", "passwd"),
            ("C:\\Users\\me\\brick wall.jpg", "brick wall.jpg"),
            ("..", "picture"),
            ("a/..", "picture"),
            (".hidden", "hidden"),
            ("", "picture"),
            ("x\0y:z.png", "xyz.png"),
        ] {
            assert_eq!(bare_name(from), to);
        }
    }

    #[test]
    fn large_pictures_shrink_and_rubbish_is_refused() {
        let wide = Picture::from_pixels("w", 4096, 8, [200, 100, 50, 255].repeat(4096 * 8)).unwrap();
        assert_eq!((wide.size, wide.average, wide.clear), ([2048, 4], [200, 100, 50], false));
        let glass = Picture::from_pixels("g", 2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
        // What cannot be seen has no say in the average.
        assert!(glass.clear && glass.average == [255, 0, 0] && glass.name == "g.png");
        assert_eq!(glass.pixels(2, 1).unwrap(), [255, 0, 0, 255, 0, 255, 0, 0]);
        assert_eq!(Picture::new("x", b"GIF89a".to_vec()).unwrap_err(), Refused::Unreadable);
        let mut state = 7u32;
        for i in 0..glass.bytes.len() {
            _ = Picture::new("cut", glass.bytes[..i].to_vec());
            let mut bad = glass.bytes.clone();
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            bad[i] ^= (state >> 24) as u8 | 1;
            _ = Picture::new("bad", bad);
        }
    }
}
