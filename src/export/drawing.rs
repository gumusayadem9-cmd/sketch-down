//! The view as lines and areas on paper, instead of pixels: `svg` and `pdf` write it.

use super::hidden::{Cover, Span, without};
use crate::camera::Camera;
use crate::fonts::Letters;
use crate::gl::{AXIS_COLORS, View};
use crate::look::{FaceStyle, Rgb, STRAY, STROKES};
use crate::render::{LINE_WORDS, Scene, TRI_WORDS};
use eframe::egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2, vec2};
use glam::{DVec3, Vec3, vec3};
use std::hash::{Hash, Hasher};

/// Lengths are in millimetres, Y down.
pub struct Drawing {
    pub size: [f64; 2],
    /// Where the picture is on the paper.
    pub frame: [f64; 4],
    /// The colour of the paper within the frame, unless it is white.
    pub ground: Option<Rgb>,
    /// A picture filling the frame, under everything else: its size and four bytes per pixel.
    pub under: Option<([u32; 2], Vec<u8>)>,
    pub marks: Vec<Mark>,
}

pub type At = [f64; 2];
pub type Rgba = [u8; 4];

#[derive(Clone, PartialEq, Debug)]
pub enum Mark {
    Line { ends: [At; 2], width: f64, color: Rgba, dash: Option<[f64; 2]> },
    /// Filled where its contours wind around a point.
    Area { loops: Vec<Vec<At>>, color: Rgba },
}

/// Places the points of the screen on the paper.
#[derive(Clone, Copy)]
pub struct Placing {
    pub screen: Rect,
    pub corner: At,
    /// Millimetres for each point.
    pub scale: f64,
}

impl Placing {
    fn at(&self, p: Pos2) -> At {
        let v = p - self.screen.min;
        [self.corner[0] + v.x as f64 * self.scale, self.corner[1] + v.y as f64 * self.scale]
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

// ---- edges ---------------------------------------------------------------------------------

fn point(w: &[u32]) -> DVec3 {
    vec3(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2])).as_dvec3()
}
/// The normals of the faces beside a line with what is packed with them, as `render::line` writes them.
fn sides(w: &[u32]) -> [(Vec3, i16); 2] {
    let shorts = |w: u32| {
        let [a, b, c, d] = w.to_ne_bytes();
        [i16::from_ne_bytes([a, b]), i16::from_ne_bytes([c, d])]
    };
    [0, 2].map(|i| {
        let ([x, y], [z, m]) = (shorts(w[i]), shorts(w[i + 1]));
        (vec3(x as f32, y as f32, z as f32), m)
    })
}

/// How a line is drawn, decided the way the shader for lines does it.
struct Pen {
    width: f32,
    color: Rgb,
    dotted: bool,
    /// Neither part of a curve nor of a smooth surface, so that the style may decorate its ends.
    plain: bool,
    /// Drawn in one exact stroke.
    steady: bool,
}

/// Where a stroke misses a point of the model, in points; the same for every line that ends there.
fn miss(p: DVec3, stroke: u32) -> Vec2 {
    let mut h = std::hash::DefaultHasher::new();
    p.to_array().map(f64::to_bits).hash(&mut h);
    stroke.hash(&mut h);
    let part = |k: u32| ((h.finish() >> k & 0xffff) as f32 / 65535.0 * 2.0 - 1.0) * STRAY;
    vec2(part(0), part(16))
}

impl Pen {
    fn of(w: &[u32], v: &View, lines: f32) -> Option<Self> {
        let (s, own) = (&v.style, f32::from_bits(w[7]));
        let [(m, faces), (n, flags)] = sides(&w[8..12]);
        let (a, mid) = (point(w).as_vec3(), ((point(w) + point(&w[3..])) * 0.5).as_vec3());
        let mut width = own;
        if own == 0.0 {
            let to = (v.eye.truncate() - a * v.eye.w).normalize_or_zero() / 32767.0;
            let contour = faces < 2 || faces == 2 && m.dot(to) * n.dot(to) > -2e-4;
            width = match (contour && s.profiles, flags & 1 == 0 && s.edges) {
                (true, _) => s.profile_width,
                (_, true) => 1.1,
                _ => 0.0,
            };
            let [near, far] = v.extent;
            if s.depth_cue && far > near {
                let t = ((v.depth.dot(mid.extend(1.0)) - near) / (far - near)).clamp(0.0, 1.0);
                width *= 2.2 + (0.75 - 2.2) * t;
            }
        }
        if width <= 0.0 {
            return None;
        }
        let [r, g, b, alpha] = w[6].to_ne_bytes();
        let along = || {
            let d = (v.axes_along.transpose().transform_vector3((point(&w[3..]) - point(w)).normalize_or_zero().as_vec3())).abs();
            d.to_array().iter().position(|c| *c > 0.99999).map(|i| AXIS_COLORS[i])
        };
        let ink = if s.by_axis { along().unwrap_or(s.edge) } else { s.edge };
        let mut color = match (alpha > 0, flags & 4 != 0) {
            (true, _) => [r, g, b],
            (_, true) => mix(ink, s.background, 0.6),
            _ => ink,
        };
        if let Some(([from, to], haze)) = v.fog {
            color = mix(color, haze, ((v.depth.dot(mid.extend(1.0)) - from) / (to - from)).clamp(0.0, 1.0));
        }
        Some(Self { width: width * lines, color, dotted: flags & 8 != 0, plain: own == 0.0 && flags & 3 == 0, steady: own > 0.0 || !s.jitter })
    }
}

/// The lines of the scenes that can be seen, the thicker ones last. `lines` multiplies their widths.
pub fn edges(scenes: [&Scene; 2], camera: &Camera, v: &View, on: &Placing, lines: f32) -> Vec<Mark> {
    let s = &v.style;
    let solid = s.face != FaceStyle::Wireframe;
    let tris = scenes.iter().flat_map(|s| s.tris.chunks_exact(3 * TRI_WORDS)).map(|t| [0, 1, 2].map(|i| point(&t[i * TRI_WORDS..])));
    let tris: Vec<_> = if solid { tris.collect() } else { vec![] };
    let largest = tris.iter().flatten().map(|p| p.abs().max_element()).fold(0.0, f64::max);
    // Points are stored with seven digits.
    let mut cover = Cover::new(camera, on.screen, tris.into_iter(), 1e-7 + largest * 1e-6);
    let mut out = vec![];
    for w in scenes.iter().rev().flat_map(|s| s.lines.chunks_exact(LINE_WORDS)) {
        let (a, b) = (point(w), point(&w[3..]));
        let Some(pen) = Pen::of(w, v, lines) else { continue };
        let Some(whole) = cover.within(a, b) else { continue };
        let seen = if solid { cover.visible(a, b, whole) } else { vec![whole] };
        let mut draw = |t: Span, pen: &Pen, dash: Option<[f64; 2]>, pale: f32, stroke: u32| {
            let Some([mut p, mut q]) = camera.project_seg(a.lerp(b, t[0]), a.lerp(b, t[1]), on.screen) else { return };
            if p.distance(q) < 1e-3 {
                // Seen from its end.
                return;
            }
            if !pen.steady {
                let [from, to] = [miss(a, stroke), miss(b, stroke)];
                (p, q) = (p + from + (to - from) * t[0] as f32, q + from + (to - from) * t[1] as f32);
            }
            let d = (q - p).normalized();
            let ends = [t[0] <= 1e-9, t[1] >= 1.0 - 1e-9];
            let (width, color) = (pen.width as f64 * on.scale, mix(pen.color, s.background, pale));
            let mut line = |p: Pos2, q: Pos2, width: f64| {
                let [r, g, b] = color;
                out.push(Mark::Line { ends: [on.at(p), on.at(q)], width, color: [r, g, b, 255], dash });
            };
            if pen.plain && dash.is_none() {
                let (from, to) = (p, q);
                if s.extensions {
                    p -= d * if ends[0] { s.extension } else { 0.0 };
                    q += d * if ends[1] { s.extension } else { 0.0 };
                }
                if s.endpoints {
                    let (thick, reach) = ((pen.width + 2.4 * lines) as f64 * on.scale, 7.0f32.min(from.distance(to)));
                    for (end, e, d) in [(ends[0], from, d), (ends[1], to, -d)] {
                        if end {
                            line(e, e + d * reach, thick);
                        }
                    }
                }
            }
            line(p, q, width);
        };
        let dots = |on_off: [f64; 2]| Some(on_off.map(|x| x * on.scale * lines as f64));
        if (s.back_edges || s.xray) && solid {
            for t in without(whole, seen.clone()) {
                if s.back_edges { draw(t, &pen, dots([4.0, 3.0]), 0.25, 0) } else { draw(t, &pen, None, 0.6, 0) }
            }
        }
        for stroke in 0..if pen.steady { 1 } else { STROKES } {
            for t in &seen {
                draw(*t, &pen, if pen.dotted { dots([2.0, 4.0]) } else { None }, 0.0, stroke);
            }
        }
    }
    // Thin lines must not cut through outlines.
    let width = |m: &Mark| if let Mark::Line { width, .. } = m { (width * 1000.0) as i64 } else { 0 };
    out.sort_by_key(width);
    out
}

// ---- what egui paints -----------------------------------------------------------------------

/// Turns painted shapes into marks; letters become areas.
pub fn painted(shapes: &[Shape], on: &Placing, letters: &mut Letters, out: &mut Vec<Mark>) {
    let line = |ends: [Pos2; 2], s: &Stroke, out: &mut Vec<Mark>| {
        if s.width > 0.0 && s.color.a() > 0 {
            out.push(Mark::Line { ends: ends.map(|p| on.at(p)), width: s.width as f64 * on.scale, color: s.color.to_srgba_unmultiplied(), dash: None });
        }
    };
    let area = |loops: Vec<Vec<At>>, c: Color32, out: &mut Vec<Mark>| {
        if c.a() > 0 && !loops.is_empty() {
            out.push(Mark::Area { loops, color: c.to_srgba_unmultiplied() });
        }
    };
    for s in shapes {
        match s {
            Shape::Vec(v) => painted(v, on, letters, out),
            Shape::LineSegment { points, stroke } => line(*points, stroke, out),
            Shape::Circle(c) => {
                let round = |r: f32| (0..48).map(|i| on.at(c.center + Vec2::angled(i as f32 * std::f32::consts::TAU / 48.0) * r)).collect::<Vec<_>>();
                if c.stroke.width > 0.0 {
                    area(vec![round(c.radius + c.stroke.width * 0.5)], c.stroke.color, out);
                }
                area(vec![round(c.radius - c.stroke.width * 0.5)], c.fill, out);
            }
            Shape::Text(t) => {
                let turn = eframe::egui::emath::Rot2::from_angle(t.angle);
                for row in &t.galley.rows {
                    for g in &row.glyphs {
                        let size = t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size) as f64;
                        let base = row.pos.to_vec2() + g.pos.to_vec2();
                        let place = |p: &glam::DVec2| on.at(t.pos + turn * (base + Vec2::new((p.x * size) as f32, (-p.y * size) as f32)));
                        let loops = letters.of(g.chr).iter().map(|o| o.points.iter().map(place).collect()).collect();
                        area(loops, t.override_text_color.unwrap_or(t.fallback_color), out);
                    }
                }
            }
            _ => {}
        }
    }
}
