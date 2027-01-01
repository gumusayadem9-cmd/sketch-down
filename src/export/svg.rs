//! Scalable Vector Graphics, for browsers and drawing programs.

use super::drawing::{At, Drawing, Mark, Rgba};
use std::fmt::Write;

fn paint(c: Rgba, what: &str) -> String {
    let [r, g, b, a] = c;
    let clear = if a < 255 { format!(" {what}-opacity=\"{:.3}\"", a as f64 / 255.0) } else { String::new() };
    format!("{what}=\"#{r:02x}{g:02x}{b:02x}\"{clear}")
}

pub fn write(d: &Drawing) -> Vec<u8> {
    let [w, h] = d.size;
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{w:.3}mm\" height=\"{h:.3}mm\" viewBox=\"0 0 {w:.3} {h:.3}\">\n"
    );
    let [x, y, fw, fh] = d.frame;
    let place = format!("x=\"{x:.3}\" y=\"{y:.3}\" width=\"{fw:.3}\" height=\"{fh:.3}\"");
    // Nothing reaches beyond the picture, not even the thick end of a line.
    _ = writeln!(s, "<clipPath id=\"frame\"><rect {place}/></clipPath>\n<g clip-path=\"url(#frame)\" stroke-linecap=\"round\" stroke-linejoin=\"round\">");
    if let Some([r, g, b]) = d.ground {
        _ = writeln!(s, "<rect {place} fill=\"#{r:02x}{g:02x}{b:02x}\"/>");
    }
    if let Some((size, px)) = &d.under
        && let Some(png) = super::png(*size, px)
    {
        _ = writeln!(s, "<image {place} preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{}\"/>", crate::material::to_base64(&png));
    }
    for m in &d.marks {
        match m {
            Mark::Line { ends: [a, b], width, color, dash } => {
                let dash = dash.map_or(String::new(), |[on, off]| format!(" stroke-dasharray=\"{on:.3} {off:.3}\" stroke-linecap=\"butt\""));
                _ = writeln!(s, "<line x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\" stroke-width=\"{width:.3}\" {}{dash}/>", a[0], a[1], b[0], b[1], paint(*color, "stroke"));
            }
            Mark::Area { loops, color } => {
                let path = |l: &Vec<At>| {
                    let mut p = String::new();
                    l.iter().enumerate().for_each(|(i, q)| _ = write!(p, "{}{:.3} {:.3}", if i == 0 { 'M' } else { 'L' }, q[0], q[1]));
                    p + "Z"
                };
                _ = writeln!(s, "<path d=\"{}\" {}/>", loops.iter().map(path).collect::<String>(), paint(*color, "fill"));
            }
        }
    }
    s += "</g>\n</svg>\n";
    s.into_bytes()
}
