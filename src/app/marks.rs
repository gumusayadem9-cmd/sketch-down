//! How an inference is shown: markers, guiding lines and names.

use super::infer::{ALONG, Lines};
use super::snap::{AXES, AXIS_COLORS, Guide, Kind, Rel, Snap, clip};
use super::tools::Pointer;
use super::{App, PREVIEW};
use crate::geom::Basis;
use crate::render::Item;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use glam::DVec3;

/// Relations to other geometry, and points inside closed groups.
const MAGENTA: Color32 = Color32::from_rgb(222, 32, 190);

/// What touches a curve.
pub const CYAN: Color32 = Color32::from_rgb(0, 170, 210);

fn from_color(axis: usize) -> Color32 {
    if axis == ALONG { MAGENTA } else { AXIS_COLORS[axis] }
}

impl Snap {
    /// Colour of the line from the anchor.
    pub fn line_color(&self) -> Color32 {
        match self.kind {
            Kind::Axis(i) => AXIS_COLORS[i],
            Kind::Along(Rel::Tangent) => CYAN,
            Kind::Along(_) => MAGENTA,
            Kind::Face if self.via.locked => MAGENTA,
            _ if self.via.rim.is_some() => CYAN,
            _ => PREVIEW,
        }
    }
}

impl App {
    /// Line from the start of an operation to the pointer, coloured by axis, with its length.
    pub fn rubber_band(&self, p: &Painter, from: DVec3, e: &Pointer) {
        let guided = matches!(e.snap.kind, Kind::Axis(_) | Kind::Along(_));
        let w = if e.snap.via.locked { 3.8 } else if guided { 2.2 } else { 1.8 };
        self.seg(p, from, e.snap.p, Stroke::new(w, e.snap.line_color()));
        self.measured(p, e, &self.unit.fmt(self.dist(from, e.snap.p)));
    }

    fn dotted(&self, p: &Painter, a: DVec3, b: DVec3, c: Color32) {
        let f = self.frame();
        let on = self.camera.project_seg(f.world(a), f.world(b), self.rect);
        if let Some([a, b]) = on.and_then(|[a, b]| clip(self.rect.expand(4.0), a, b)) {
            p.extend(Shape::dotted_line(&[a, b], c, 5.0, 1.2));
        }
    }

    /// Marker and name of the inferred point, with the geometry it was inferred from.
    pub fn mark_snap(&self, p: &Painter, e: &Pointer) {
        let (s, via) = (&e.snap, &e.snap.via);
        for r in &self.infer.rims {
            if let Some(q) = self.camera.project(r.centre, self.rect) {
                let s = Stroke::new(1.0, Color32::from_gray(90));
                p.line_segment([q - vec2(4.0, 0.0), q + vec2(4.0, 0.0)], s);
                p.line_segment([q - vec2(0.0, 4.0), q + vec2(0.0, 4.0)], s);
            }
        }
        self.show_lock(p, s);
        if matches!(s.kind, Kind::Along(_)) {
            if let Some([a, b]) = via.edge {
                self.seg(p, a, b, Stroke::new(3.0, MAGENTA));
                if s.kind == Kind::Along(Rel::Extension) {
                    let near = if a.distance(s.p) < b.distance(s.p) { a } else { b };
                    self.dotted(p, near, s.p, MAGENTA);
                }
            }
        }
        if let Some(r) = via.rim.and_then(|i| self.infer.rims.get(i)) {
            let f = self.frame();
            let last = r.line.last().filter(|_| r.closed).copied();
            let line: Vec<DVec3> = last.into_iter().chain(r.line.iter().copied()).collect();
            line.windows(2).for_each(|w| self.seg(p, f.local(w[0]), f.local(w[1]), Stroke::new(3.0, CYAN)));
        }
        if let Some(f) = via.face.filter(|_| via.locked || matches!(s.kind, Kind::Along(_))) {
            self.tint_face(p, f, MAGENTA.gamma_multiply(0.25));
        }
        for (q, axis) in via.from.into_iter().flatten() {
            self.dotted(p, q, s.p, from_color(axis));
            self.project(q).into_iter().for_each(|q| _ = p.circle_filled(q, 2.5, from_color(axis)));
        }
        if let Some(q) = via.foot {
            self.dotted(p, q, s.p, Color32::from_gray(70));
            self.project(q).into_iter().for_each(|q| _ = p.circle_filled(q, 3.0, Color32::from_gray(70)));
        }
        let Some(q) = self.project(s.p) else { return };
        if let Some((name, c)) = self.snap_name(s) {
            marker(p, q, s.kind, c);
            p.text(e.pos + vec2(20.0, 8.0), Align2::LEFT_CENTER, name, FontId::proportional(12.0), c);
        }
    }

    fn snap_name(&self, s: &Snap) -> Option<(String, Color32)> {
        let (name, c) = match s.kind {
            Kind::End if s.p == DVec3::ZERO => (self.t("Başlangıç noktası (orijin)", "Origin"), Color32::from_rgb(30, 170, 80)),
            Kind::End if matches!(s.via.owner, Some(Item::Note(_))) => (self.t("Kılavuz noktası", "Guide point"), Color32::from_rgb(30, 170, 80)),
            Kind::Edge if s.via.guide == Some(Guide::Line) => (self.t("Kılavuz üzerinde", "On guide"), Color32::from_rgb(120, 80, 190)),
            Kind::Edge if let Some(Guide::Axis(i)) = s.via.guide => (
                [self.t("X ekseni üzerinde", "On the X axis"), self.t("Y ekseni üzerinde", "On the Y axis"), self.t("Z ekseni üzerinde", "On the Z axis")][i],
                AXIS_COLORS[i],
            ),
            Kind::End if s.via.rim.is_some() => (self.t("Noktada teğet", "Tangent at vertex"), CYAN),
            Kind::End => (self.t("Uç nokta", "Endpoint"), Color32::from_rgb(30, 170, 80)),
            Kind::Mid => (self.t("Orta nokta", "Midpoint"), Color32::from_rgb(20, 170, 200)),
            Kind::ArcMid => (self.t("Yay orta noktası", "Arc midpoint"), Color32::from_rgb(20, 170, 200)),
            Kind::Center => (self.t("Merkez", "Center"), Color32::from_rgb(20, 90, 160)),
            Kind::Cross => (self.t("Kesişim", "Intersection"), Color32::from_rgb(214, 30, 30)),
            Kind::Edge => (self.t("Kenar üzerinde", "On edge"), Color32::from_rgb(214, 48, 49)),
            Kind::Face if s.via.owner.is_some() && self.on_cut(s.p) => return Some((self.t("Kesit üzerinde", "On section").into(), Color32::from_rgb(200, 100, 0))),
            Kind::Face => (self.t("Yüzey üzerinde", "On face"), Color32::from_rgb(40, 90, 220)),
            Kind::Axis(i) => (
                [self.t("X ekseninde", "On X axis"), self.t("Y ekseninde", "On Y axis"), self.t("Z ekseninde", "On Z axis")][i],
                AXIS_COLORS[i],
            ),
            Kind::From(_) => (self.t("Noktayla hizalı", "From point"), Color32::from_gray(50)),
            Kind::Along(r) => (
                match r {
                    Rel::Parallel => self.t("Kenara paralel", "Parallel to edge"),
                    Rel::Perpendicular => self.t("Kenara dik", "Perpendicular to edge"),
                    Rel::Extension => self.t("Kenarın devamı", "Extend edge"),
                    Rel::Normal => self.t("Yüzeye dik", "Perpendicular to face"),
                    Rel::Tangent => self.t("Yaya teğet", "Tangent to curve"),
                    Rel::Through => self.t("Noktadan geçiyor", "Through point"),
                },
                if r == Rel::Tangent { CYAN } else { MAGENTA },
            ),
            Kind::Free => return None,
        };
        Some(match s.via.owner {
            Some(Item::Outside) => (format!("{name} ({})", self.t("grubun dışında", "outside active")), c),
            Some(Item::Inst(_)) => (format!("{name} ({})", self.t("grup içinde", "in group")), MAGENTA),
            _ => (name.into(), c),
        })
    }

    /// Before the first click a lock is otherwise invisible: a stroke along the axis, or the plane.
    fn show_lock(&self, p: &Painter, s: &Snap) {
        let ctx = self.tool().snapping();
        if self.infer.lines != Lines::All {
            let text = match self.infer.lines {
                Lines::None => self.t("Çizgi çıkarımı kapalı", "Linear inference off"),
                _ => self.t("Yalnız paralel / dik", "Parallel / perpendicular only"),
            };
            self.label(p, self.rect.left_bottom() + vec2(14.0, -28.0), text);
        }
        if ctx.anchor.is_some() {
            return;
        }
        let Some(n) = self.lock_normal().or_else(|| self.held_normal(&ctx)) else { return };
        let c = AXES.iter().position(|a| a.dot(n).abs() > 1.0 - 1e-9).map_or(MAGENTA, |i| AXIS_COLORS[i]);
        // About the same size on screen at any distance.
        let f = self.frame();
        let size = self.camera.span(f.world(s.p), self.rect, 24.0);
        let part = |d: DVec3| f.along(d, size).unwrap_or(d);
        if ctx.axes {
            self.seg(p, s.p - part(n), s.p + part(n), Stroke::new(3.0, c));
        } else {
            let b = Basis::new(s.p, n);
            let (u, v) = (part(b.u), part(b.v));
            let q = [s.p - u - v, s.p + u - v, s.p + u + v, s.p - u + v];
            (0..4).for_each(|i| self.seg(p, q[i], q[(i + 1) % 4], Stroke::new(2.0, c)));
        }
    }
}

fn marker(p: &Painter, q: Pos2, k: Kind, c: Color32) {
    let edge = Stroke::new(1.5, Color32::WHITE);
    match k {
        Kind::Cross => {
            for (w, c) in [(4.5, Color32::WHITE), (2.2, c)] {
                p.line_segment([q - vec2(4.5, 4.5), q + vec2(4.5, 4.5)], Stroke::new(w, c));
                p.line_segment([q - vec2(4.5, -4.5), q + vec2(4.5, -4.5)], Stroke::new(w, c));
            }
        }
        Kind::Edge => _ = p.rect(Rect::from_center_size(q, vec2(8.5, 8.5)), 0.0, c, edge, StrokeKind::Middle),
        Kind::Face => {
            let d = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|v| q + v);
            p.add(Shape::convex_polygon(d.to_vec(), c, edge));
        }
        Kind::From(_) => _ = p.circle(q, 3.5, Color32::WHITE, Stroke::new(1.5, c)),
        _ => _ = p.circle(q, 4.5, c, edge),
    }
}
