//! Toolbar icons drawn as vectors, so there are no image assets to ship.

use crate::app::Tool;
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

pub fn draw(p: &Painter, rect: Rect, tool: Tool, fg: Color32) {
    let at = |x: f32, y: f32| pos2(rect.left() + x / 24.0 * rect.width(), rect.top() + y / 24.0 * rect.height());
    let k = rect.width() / 24.0;
    let s = Stroke::new(1.6 * k, fg);
    let accent = Color32::from_rgb(222, 74, 60);
    let red = Stroke::new(1.8 * k, accent);
    let poly = |pts: &[(f32, f32)], s: Stroke| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    let fill = |pts: &[(f32, f32)], c: Color32| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect::<Vec<Pos2>>(), c, s));
    };
    let dot = |x: f32, y: f32| {
        p.circle_filled(at(x, y), 2.2 * k, accent);
    };
    let soft = fg.gamma_multiply(0.18);
    match tool {
        Tool::Select => fill(&[(7., 3.), (18., 13.), (12.5, 13.8), (9.5, 19.)], soft),
        Tool::Line => {
            poly(&[(5., 19.), (19., 5.)], s);
            dot(5., 19.);
            dot(19., 5.);
        }
        Tool::Rect => {
            fill(&[(4., 7.), (20., 7.), (20., 17.), (4., 17.)], soft);
            dot(4., 17.);
            dot(20., 7.);
        }
        Tool::Circle => {
            p.circle(at(12., 12.), 8.0 * k, soft, s);
            poly(&[(12., 12.), (20., 12.)], red);
        }
        Tool::PushPull => {
            fill(&[(3., 16.), (12., 20.5), (21., 16.), (12., 11.5)], soft);
            poly(&[(12., 15.), (12., 3.)], red);
            poly(&[(8.5, 6.5), (12., 3.), (15.5, 6.5)], red);
        }
        Tool::Move => {
            poly(&[(12., 3.), (12., 21.)], s);
            poly(&[(3., 12.), (21., 12.)], s);
            for (a, b, c) in [
                ((9.5, 5.5), (12., 3.), (14.5, 5.5)),
                ((9.5, 18.5), (12., 21.), (14.5, 18.5)),
                ((5.5, 9.5), (3., 12.), (5.5, 14.5)),
                ((18.5, 9.5), (21., 12.), (18.5, 14.5)),
            ] {
                poly(&[a, b, c], red);
            }
        }
        Tool::Erase => {
            fill(&[(4., 14.), (13., 5.), (20., 12.), (11., 21.)], soft);
            poly(&[(8.5, 9.5), (15.5, 16.5)], s);
        }
        Tool::Paint => {
            fill(&[(5., 10.), (13., 4.), (19., 12.), (11., 18.)], soft);
            p.circle_filled(at(19.5, 17.5), 2.6 * k, accent);
        }
        Tool::Measure => {
            fill(&[(3., 9.), (21., 9.), (21., 15.), (3., 15.)], soft);
            for x in [7., 11., 15.] {
                poly(&[(x, 9.), (x, 12.)], red);
            }
        }
        Tool::Orbit => {
            p.circle_stroke(at(12., 12.), 3.0 * k, s);
            let arc: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = 0.5 + i as f32 / 20.0 * 5.0;
                    at(12. + 8.5 * a.cos(), 12. + 8.5 * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, s));
            poly(&[(17., 3.8), (18.2, 7.2), (21.4, 5.4)], red);
        }
        Tool::Pan => {
            poly(&[(4., 12.), (20., 12.)], s);
            poly(&[(8., 8.), (4., 12.), (8., 16.)], s);
            poly(&[(16., 8.), (20., 12.), (16., 16.)], s);
        }
    }
}
