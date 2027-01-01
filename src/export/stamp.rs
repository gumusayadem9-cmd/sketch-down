//! Puts what egui paints over the view onto a finished picture, without the graphics card.

use eframe::egui::epaint::{ClippedPrimitive, ImageData, Primitive, Vertex, textures::TexturesDelta};
use eframe::egui::{Color32, ColorImage, Pos2, Rect, Shape};
use eframe::egui::{Context, LayerId, Painter, RawInput, ViewportId};

/// What a painter left behind.
pub struct Painted {
    pub shapes: Vec<Shape>,
    prims: Vec<ClippedPrimitive>,
    letters: ColorImage,
}

/// Lets `f` paint on a sheet of its own, which has nothing to do with the window.
/// `scale` is the number of pixels for each of its points.
pub fn paint(size: Rect, scale: f32, f: impl FnOnce(&Painter)) -> Painted {
    let ctx = Context::default();
    let mut input = RawInput { screen_rect: Some(size), max_texture_side: Some(8192), ..Default::default() };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
    let mut f = Some(f);
    let mut out = ctx.run_pass(input, |ctx| {
        if let Some(f) = f.take() {
            f(&ctx.layer_painter(LayerId::background()).with_clip_rect(size));
        }
    });
    let shapes = out.shapes.iter().map(|s| s.shape.clone()).collect();
    let letters = letters(&out.textures_delta);
    // There is no texture to keep up to date.
    out.textures_delta.clear();
    Painted { prims: ctx.tessellate(out.shapes, out.pixels_per_point), letters, shapes }
}

/// The sheet of letters, which always comes whole the first time.
fn letters(d: &TexturesDelta) -> ColorImage {
    let mut sheet = ColorImage::filled([1, 1], Color32::WHITE);
    for d in d.set.iter().flat_map(|(_, d)| d) {
        let ImageData::Color(new) = &d.image;
        match d.pos {
            None => sheet = ColorImage::clone(new),
            Some([x, y]) => {
                for (row, line) in new.pixels().chunks_exact(new.resolution()[0].max(1)).enumerate() {
                    let at = (y + row) * sheet.resolution()[0] + x;
                    if let Some(to) = sheet.pixels_mut().get_mut(at..at + line.len()) {
                        to.copy_from_slice(line);
                    }
                }
            }
        }
    }
    sheet
}

impl Painted {
    /// Blends it over a picture with four bytes per pixel, not multiplied by their opacity,
    /// that begins at the top left of the sheet.
    pub fn stamp(&self, px: &mut [u8], [w, h]: [u32; 2], scale: f32) {
        for p in &self.prims {
            let Primitive::Mesh(m) = &p.primitive else { continue };
            for t in m.indices.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.vertices.get(i as usize).copied().unwrap_or_default());
                triangle(px, [w as i32, h as i32], [a, b, c].map(|v| Vertex { pos: (v.pos.to_vec2() * scale).to_pos2(), ..v }), &self.letters);
            }
        }
    }
}

/// Twice the signed area of a triangle.
fn cross(a: Pos2, b: Pos2, c: Pos2) -> f64 {
    let d = |p: Pos2, q: Pos2| ((q.x - p.x) as f64, (q.y - p.y) as f64);
    let ((x, y), (u, v)) = (d(a, b), d(a, c));
    x * v - y * u
}

fn triangle(px: &mut [u8], [w, h]: [i32; 2], mut v: [Vertex; 3], letters: &ColorImage) {
    let mut area = cross(v[0].pos, v[1].pos, v[2].pos);
    if area < 0.0 {
        v.swap(1, 2);
        area = -area;
    }
    if !(area > 1e-9 && area < 1e12) {
        return;
    }
    let p = v.map(|v| v.pos);
    let range = |f: fn(Pos2) -> f32, most: i32| {
        let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(l, h), q| (l.min(f(*q)), h.max(f(*q))));
        (lo.floor().max(0.0) as i32, (hi.ceil().min(most as f32)) as i32)
    };
    let ((x0, x1), (y0, y1)) = (range(|q| q.x, w), range(|q| q.y, h));
    // Of two triangles with a common side, only one paints the pixels on it.
    let owns = |a: Pos2, b: Pos2| a.y > b.y || a.y == b.y && a.x < b.x;
    for y in y0..y1 {
        for x in x0..x1 {
            let q = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
            let side = |i: usize| cross(p[(i + 1) % 3], p[(i + 2) % 3], q);
            let k = [side(0), side(1), side(2)];
            if (0..3).any(|i| k[i] < 0.0 || k[i] == 0.0 && !owns(p[(i + 1) % 3], p[(i + 2) % 3])) {
                continue;
            }
            let k = k.map(|k| (k / area) as f32);
            let mix = |f: &dyn Fn(&Vertex) -> f32| f(&v[0]) * k[0] + f(&v[1]) * k[1] + f(&v[2]) * k[2];
            let ink = sample(letters, mix(&|v| v.uv.x), mix(&|v| v.uv.y));
            let c: [f32; 4] = std::array::from_fn(|i| mix(&|v| v.color.to_array()[i] as f32) * ink[i]);
            let at = (y as usize * w as usize + x as usize) * 4;
            if let Some(to) = px.get_mut(at..at + 4) {
                over(to, c);
            }
        }
    }
}

/// Blends a colour from 0 to 255, multiplied by its opacity, over one that is not.
fn over(to: &mut [u8], c: [f32; 4]) {
    let (a, b) = (c[3] / 255.0, to[3] as f32 / 255.0);
    let whole = a + b * (1.0 - a);
    if a <= 0.0 || whole <= 0.0 {
        return;
    }
    for i in 0..3 {
        to[i] = ((c[i] + to[i] as f32 * b * (1.0 - a)) / whole).round().clamp(0.0, 255.0) as u8;
    }
    to[3] = (whole * 255.0).round() as u8;
}

/// Between the four nearest pixels, 0 to 1.
fn sample(t: &ColorImage, u: f32, v: f32) -> [f32; 4] {
    let [w, h] = t.resolution();
    let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
    let (i, j) = (x.floor(), y.floor());
    let (s, r) = (x - i, y - j);
    let at = |i: f32, j: f32| t.pixels()[(j.clamp(0.0, h as f32 - 1.0) as usize) * w + i.clamp(0.0, w as f32 - 1.0) as usize].to_array();
    let [a, b, c, d] = [at(i, j), at(i + 1.0, j), at(i, j + 1.0), at(i + 1.0, j + 1.0)];
    std::array::from_fn(|k| {
        let [a, b, c, d] = [a, b, c, d].map(|p| p[k] as f32 / 255.0);
        (a * (1.0 - s) + b * s) * (1.0 - r) + (c * (1.0 - s) + d * s) * r
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Align2, FontId, pos2, vec2};

    fn sheet(scale: f32, clear: bool, f: impl FnOnce(&Painter)) -> Vec<u8> {
        let size = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
        let [w, h] = [40.0 * scale, 20.0 * scale].map(|x| x as u32);
        let mut px = if clear { vec![0; (w * h * 4) as usize] } else { vec![255; (w * h * 4) as usize] };
        paint(size, scale, f).stamp(&mut px, [w, h], scale);
        px
    }

    #[test]
    fn half_clear_shapes_cover_evenly() {
        // Made of several triangles, whose common sides must be neither missed nor painted twice.
        let c = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
        let px = sheet(3.0, false, |p| _ = p.rect_filled(Rect::from_min_size(pos2(4.0, 4.0), vec2(20.0, 9.0)), 0.0, c));
        let inner = |x: usize, y: usize| &px[(y * 120 + x) * 4..][..4];
        for y in 16..36 {
            for x in 16..68 {
                assert_eq!(inner(x, y), [255, 127, 127, 255], "{x} {y}");
            }
        }
        assert_eq!(inner(5, 5), [255; 4]);
    }
    #[test]
    fn writing_grows_with_the_picture() {
        let ink = |scale: f32| {
            let px = sheet(scale, true, |p| _ = p.text(pos2(20.0, 10.0), Align2::CENTER_CENTER, "Ağ 5", FontId::proportional(13.0), Color32::BLACK));
            px.chunks(4).map(|p| p[3] as f64 / 255.0).sum::<f64>() / (scale * scale) as f64
        };
        let (a, b) = (ink(3.0), ink(9.0));
        assert!(a > 10.0 && (a / b - 1.0).abs() < 0.25, "{a} {b}");
    }
    #[test]
    fn paint_on_nothing_keeps_its_colour() {
        let px = sheet(1.0, true, |p| _ = p.rect_filled(Rect::from_min_size(pos2(4.0, 4.0), vec2(20.0, 9.0)), 0.0, Color32::from_rgba_unmultiplied(200, 100, 0, 128)));
        let p = &px[(8 * 40 + 12) * 4..][..4];
        assert!(p.iter().zip([200u8, 100, 0, 128]).all(|(a, b)| a.abs_diff(b) < 2), "{p:?}");
    }
}
