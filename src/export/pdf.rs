//! Portable Document Format: one page of its true size, for printing.

use super::drawing::{Drawing, Mark, Rgba};
use std::collections::BTreeSet;
use std::fmt::Write;

/// The compressed rows within a PNG file, which PDF reads as they are.
fn rows(png: &[u8]) -> Option<Vec<u8>> {
    let mut rest = png.get(8..)?;
    let mut out = vec![];
    while rest.len() >= 12 {
        let n = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if &rest[4..8] == b"IDAT" {
            out.extend(rest.get(8..8 + n)?);
        }
        rest = rest.get(12 + n..)?;
    }
    Some(out)
}

/// A picture over white paper, which needs no opacity.
fn image(size: [u32; 2], px: &[u8]) -> Option<Vec<u8>> {
    let over = |p: &[u8]| [0, 1, 2].map(|i| ((p[i] as u32 * p[3] as u32 + 255 * (255 - p[3] as u32)) / 255) as u8);
    let rgb = image::RgbImage::from_raw(size[0], size[1], px.chunks_exact(4).flat_map(over).collect())?;
    let mut png = std::io::Cursor::new(vec![]);
    rgb.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let data = rows(png.get_ref())?;
    let [w, h] = size;
    let mut o = format!(
        "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {w} >> /Length {} >>\nstream\n",
        data.len()
    )
    .into_bytes();
    o.extend(data);
    o.extend(b"\nendstream");
    Some(o)
}

/// Colours and widths in use, which are only written when they change.
#[derive(Default)]
struct State {
    stroke: Option<Rgba>,
    fill: Option<Rgba>,
    alpha: Option<u8>,
    width: Option<f64>,
    dash: Option<[f64; 2]>,
}

impl State {
    fn color(&mut self, out: &mut String, c: Rgba, line: bool) {
        if self.alpha != Some(c[3]) {
            _ = writeln!(out, "/A{} gs", c[3]);
            self.alpha = Some(c[3]);
        }
        let (now, operator) = if line { (&mut self.stroke, "RG") } else { (&mut self.fill, "rg") };
        if now.replace(c).is_none_or(|n| n[..3] != c[..3]) {
            let [r, g, b] = [c[0], c[1], c[2]].map(|x| x as f32 / 255.0);
            _ = writeln!(out, "{r:.3} {g:.3} {b:.3} {operator}");
        }
    }
}

pub fn write(d: &Drawing) -> Vec<u8> {
    const POINTS: f64 = 72.0 / 25.4;
    let [w, h] = d.size;
    let [x, y, fw, fh] = d.frame;
    // Millimetres from the top left from here on.
    let mut s = format!("{POINTS:.6} 0 0 -{POINTS:.6} 0 {:.3} cm\n{x:.3} {y:.3} {fw:.3} {fh:.3} re W n\n1 J 1 j\n", h * POINTS);
    if let Some(c) = d.ground {
        let [r, g, b] = c.map(|x| x as f32 / 255.0);
        _ = writeln!(s, "{r:.3} {g:.3} {b:.3} rg {x:.3} {y:.3} {fw:.3} {fh:.3} re f");
    }
    let under = d.under.as_ref().and_then(|(size, px)| image(*size, px));
    if under.is_some() {
        _ = writeln!(s, "q {fw:.3} 0 0 -{fh:.3} {x:.3} {:.3} cm /Im Do Q", y + fh);
    }
    let mut now = State::default();
    let mut clear = BTreeSet::new();
    for m in &d.marks {
        match m {
            Mark::Line { ends: [a, b], width, color, dash } => {
                clear.insert(color[3]);
                now.color(&mut s, *color, true);
                if now.width.replace(*width) != Some(*width) {
                    _ = writeln!(s, "{width:.3} w");
                }
                if now.dash != *dash {
                    match dash {
                        Some([on, off]) => _ = writeln!(s, "0 J [{on:.3} {off:.3}] 0 d"),
                        None => s += "1 J [] 0 d\n",
                    }
                    now.dash = *dash;
                }
                _ = writeln!(s, "{:.3} {:.3} m {:.3} {:.3} l S", a[0], a[1], b[0], b[1]);
            }
            Mark::Area { loops, color } => {
                clear.insert(color[3]);
                now.color(&mut s, *color, false);
                for l in loops {
                    for (i, q) in l.iter().enumerate() {
                        _ = write!(s, "{:.3} {:.3} {} ", q[0], q[1], if i == 0 { 'm' } else { 'l' });
                    }
                    s += "h\n";
                }
                s += "f\n";
            }
        }
    }
    let states: String = clear.iter().map(|a| format!("/A{a} << /ca {0:.3} /CA {0:.3} >> ", *a as f64 / 255.0)).collect();
    let picture = if under.is_some() { "/XObject << /Im 5 0 R >> " } else { "" };
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Contents 4 0 R /Resources << {picture}/ExtGState << {states}>> >> >>",
            w * POINTS,
            h * POINTS
        )
        .into_bytes(),
        format!("<< /Length {} >>\nstream\n{s}endstream", s.len()).into_bytes(),
    ];
    objects.extend(under);

    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut starts = vec![];
    for (i, o) in objects.iter().enumerate() {
        starts.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    starts.iter().for_each(|s| _ = write!(end, "{s:010} 00000 n \n"));
    _ = write!(end, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1);
    out.extend(end.into_bytes());
    out
}
