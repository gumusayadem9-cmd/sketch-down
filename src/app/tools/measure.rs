//! Tape measure: lengths, guide lines and guide points, and rescaling to a measured length.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::{Kind, Snap, Snapping};
use crate::note::{Note, What};
use crate::units::Coordinates;
use eframe::egui::{Color32, Key, Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Şerit Metre",
    en: "Tape Measure",
    key: Some(Key::T),
    icon: |i| {
        i.fill(&[(3., 9.), (21., 9.), (21., 15.), (3., 15.)]);
        for x in [7., 11., 15.] {
            i.accent(&[(x, 9.), (x, 12.)]);
        }
    },
    make: || Box::new(Tape::default()),
};

/// What a measurement leaves behind.
#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Line,
    Point,
    Nothing,
}

/// The first click, with the direction of the line it was on when that is to be repeated.
#[derive(Clone, Copy)]
struct Start {
    from: DVec3,
    along: Option<DVec3>,
}

#[derive(Default)]
struct Tape {
    mode: Mode,
    start: Option<Start>,
    /// Stays visible until the next measurement or a cancel. A length typed now rescales.
    result: Option<(DVec3, DVec3)>,
    /// The guide made last, and how far it is from there.
    last: Option<(Start, DVec3)>,
}

const PURPLE: Color32 = Color32::from_rgb(120, 80, 190);

/// The part of the way from the start that is square, in the world, to the line there.
fn aside(app: &App, s: &Start, to: DVec3) -> DVec3 {
    let Some(d) = s.along else { return to - s.from };
    let f = app.frame();
    let (w, u) = (f.vector(to - s.from), f.vector(d).normalize());
    f.local(f.world(s.from) + w - u * w.dot(u)) - s.from
}

/// The edge, guide or axis that the pointer is on, whatever else it is in line with.
fn line_under(s: &Snap) -> Option<[DVec3; 2]> {
    let holds = |l: &[DVec3; 2]| {
        let d = (l[1] - l[0]).normalize_or_zero();
        (s.p - l[0]).cross(d).length() < 1e-6 && ((s.p - l[0]).dot(s.p - l[1]) <= 0.0 || s.via.guide.is_some())
    };
    let special = matches!(s.kind, Kind::End | Kind::Center | Kind::Cross);
    [s.via.under, s.via.edge].into_iter().flatten().find(holds).filter(|_| !special)
}

impl Start {
    fn by(&self, app: &App, e: &Pointer) -> DVec3 {
        let v = aside(app, self, e.snap.p);
        if e.snap.kind.exact() || self.along.is_none() {
            return v;
        }
        app.frame().along(v, app.unit.round(app.frame().len(v))).unwrap_or(v)
    }
}

impl Tape {
    fn guide(&mut self, app: &mut App, s: Start, by: DVec3) -> bool {
        if app.frame().len(by) < 1e-5 {
            return false;
        }
        let p = s.from + by;
        let what = match s.along {
            Some(d) => What::line(p, d),
            None => Some(What::Point { p, from: Some(s.from) }),
        };
        let Some(what) = what else { return false };
        app.lock = None;
        app.put_note(Note::new(what));
        app.offer_retype();
        self.last = Some((s, by));
        true
    }
    /// A typed length in the direction of `by`, or coordinates.
    fn typed_by(app: &App, text: &str, s: &Start, by: DVec3) -> Option<DVec3> {
        if let Some(c) = app.unit.parse_coordinates(text) {
            // A parallel line is as far away as the point says.
            let from = if let Coordinates::At(_) = c { DVec3::ZERO } else { s.from };
            return Some(aside(app, s, app.coordinates(text, from)?));
        }
        app.frame().along(by, app.unit.parse(text)?)
    }
    /// What the pointer is on, measured without clicking.
    fn about(app: &App, e: &Pointer) -> Option<String> {
        let (m, f, s) = (&app.doc.model, app.frame(), &e.snap);
        if s.kind.point() {
            let v = f.guides().inverse().transform_vector3(f.world(s.p) - f.world(DVec3::ZERO));
            return Some(v.to_array().map(|x| app.unit.fmt(x)).join("; "));
        }
        match (line_under(s), s.via.face) {
            _ if s.via.guide.is_some() => None,
            (Some([a, b]), _) => Some(app.unit.fmt(f.dist(a, b))),
            (_, Some(i)) if s.kind == Kind::Face => m.face(i).map(|x| app.unit.area(f.area(x.n, m.area(x)))),
            _ => None,
        }
    }
}

impl Tool for Tape {
    fn hint(&self) -> (&'static str, &'static str) {
        match (&self.start, self.mode) {
            (Some(Start { along: Some(_), .. }), _) => {
                ("Kılavuzun yerini tıkla ya da uzaklığı yaz + Enter", "Click where the guide goes or type its distance + Enter")
            }
            (Some(_), _) => ("İkinci noktayı tıkla ya da uzunluk yaz + Enter", "Click the second point or type a length + Enter"),
            (None, _) if self.result.is_some() => (
                "Modeli buna göre yeniden boyutlandırmak için istenen uzunluğu yaz + Enter",
                "Type the length this should have + Enter to resize the model",
            ),
            (None, Mode::Line) => (
                "Kenarı tıkla: paralel kılavuz · Köşeyi tıkla: ölç, kılavuz noktası · Çift tıkla: kılavuz · Ctrl: yalnızca nokta",
                "Click an edge: parallel guide · A corner: measure, guide point · Double-click: guide · Ctrl: points only",
            ),
            (None, Mode::Point) => {
                ("İki noktayı tıkla: kılavuz noktası bırakır · Ctrl: yalnızca ölç", "Click two points: leaves a guide point · Ctrl: measure only")
            }
            (None, Mode::Nothing) => ("İki noktayı tıkla: yalnızca ölçer · Ctrl: kılavuz çiz", "Click two points: only measures · Ctrl: make guides"),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        let Some(s) = self.start.take() else {
            let along = line_under(&e.snap).filter(|_| self.mode == Mode::Line);
            self.start = Some(Start { from: e.snap.p, along: along.map(|[a, b]| b - a) });
            self.result = None;
            return;
        };
        app.lock = None;
        if s.along.is_none() && (self.mode == Mode::Nothing || e.snap.kind.point()) {
            self.result = Some((s.from, e.snap.p)).filter(|(a, b)| app.dist(*a, *b) > 1e-5);
        } else {
            let by = s.by(app, e);
            self.guide(app, s, by);
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        if e.dragged && self.busy() {
            app.clear_input();
            self.press(app, e);
        } else if e.clicks == 2 && self.mode != Mode::Nothing && !e.dragged {
            self.cancel(app);
            let on_line = line_under(&e.snap).filter(|_| self.mode == Mode::Line);
            let what = match on_line {
                Some([a, b]) => What::line(a, b - a),
                None => Some(What::Point { p: e.snap.p, from: None }),
            };
            what.into_iter().for_each(|w| _ = app.put_note(Note::new(w)));
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, e: &Pointer) -> bool {
        if let Some(s) = self.start {
            let Some(by) = Self::typed_by(app, text, &s, s.by(app, e)) else { return false };
            if self.mode == Mode::Nothing {
                return false;
            }
            self.start = None;
            return self.guide(app, s, by);
        }
        let Some(((a, b), len)) = self.result.zip(app.unit.parse(text)).filter(|x| x.1 > 0.0) else { return false };
        app.rescale = Some(len / app.dist(a, b));
        true
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((s, by)) = self.last else { return false };
        Self::typed_by(app, text, &s, by).is_some_and(|by| self.guide(app, s, by))
    }
    fn ctrl(&mut self, _: &mut App) {
        self.mode = match self.mode {
            Mode::Line => Mode::Point,
            Mode::Point => Mode::Nothing,
            Mode::Nothing => Mode::Line,
        };
        if let Some(s) = &mut self.start {
            s.along = None;
        }
    }
    fn chosen(&mut self, _: &mut App) {
        self.mode = Mode::Line;
    }
    fn cancel(&mut self, _: &mut App) {
        *self = Self { mode: self.mode, ..Self::default() };
    }
    fn busy(&self) -> bool {
        self.start.is_some()
    }
    fn snapping(&self) -> Snapping<'_> {
        Snapping { anchor: self.start.map(|s| s.from), axes: true, on_axes: true, ..Default::default() }
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match self.start {
            Some(s) => {
                if let Some(d) = s.along {
                    let by = s.by(app, e);
                    let d = app.frame().along(d, 1000.0).unwrap_or(d);
                    app.seg(p, s.from + by - d, s.from + by + d, Stroke::new(1.5, PURPLE));
                    app.seg(p, s.from, s.from + by, Stroke::new(1.5, e.snap.line_color()));
                    app.tip(p, e, &app.unit.fmt(app.frame().len(by)));
                } else {
                    app.rubber_band(p, s.from, e);
                }
            }
            None => {
                let sign = ["", "+", ""][self.mode as usize];
                let text = [sign.to_owned(), Self::about(app, e).unwrap_or_default()].into_iter().filter(|t| !t.is_empty());
                app.tip(p, e, &text.collect::<Vec<_>>().join(" "));
            }
        }
        app.mark_snap(p, e);
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if let Some((a, b)) = self.result {
            app.seg(p, a, b, Stroke::new(1.5, Color32::from_rgb(180, 40, 140)));
            if let Some(q) = app.project((a + b) * 0.5) {
                app.label(p, q, &app.unit.fmt(app.dist(a, b)));
            }
        }
    }
}
