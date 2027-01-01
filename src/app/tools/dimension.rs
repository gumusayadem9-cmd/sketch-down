//! Dimensions: lengths between two points, and radii and diameters.

use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::snap::{AXES, Kind};
use crate::doc::Round;
use crate::geom::Plane;
use crate::note::{Anchor, Note, What};
use crate::render::Item;
use eframe::egui::{Painter, Stroke};
use glam::DVec3;

pub static INFO: ToolInfo = ToolInfo {
    tr: "Ölçü",
    en: "Dimension",
    key: None,
    icon: |i| {
        i.line(&[(4., 7.), (4., 20.)]);
        i.line(&[(20., 7.), (20., 20.)]);
        i.accent(&[(4., 11.), (20., 11.)]);
        i.accent(&[(2., 13.), (6., 9.)]);
        i.accent(&[(18., 13.), (22., 9.)]);
    },
    make: || Box::new(Dimension::default()),
};

#[derive(Default)]
enum State {
    #[default]
    Idle,
    From(DVec3),
    /// Everything but its place is settled. With a number, that note gets a new one.
    Place(What, Option<u32>),
}

#[derive(Default)]
struct Dimension {
    state: State,
}

/// The same with its text towards the pointer.
fn towards(app: &App, what: &What, e: &Pointer) -> What {
    let mut what = what.clone();
    match &mut what {
        What::Linear { ends: [a, b], off, along, .. } => {
            let (f, u) = (app.frame(), (b.p - a.p).normalize_or(DVec3::X));
            let mid = (a.p + b.p) * 0.5;
            let look = app.camera.forward();
            let locked = app.lock.map(|i| AXES[i]);
            // In the plane through the line and an axis that is seen best.
            let line = locked.unwrap_or(u);
            let planes = AXES.into_iter().filter(|w| w.cross(line).length() > 1e-6).map(|w| Plane::new(mid, line.cross(w)));
            let seen = |p: &Plane| f.normal(p.n).dot(look).abs();
            let Some(plane) = planes.max_by(|p, q| seen(p).total_cmp(&seen(q))) else { return what };
            let Some(p) = app.onto(e, &plane) else { return what };
            // Above or beside a slanting line its extent along an axis is measured.
            let sides: Vec<DVec3> = AXES.into_iter().filter(|w| w.dot(plane.n).abs() < 1e-6).collect();
            let between = |w: &DVec3| (p - a.p).dot(*w) * (p - b.p).dot(*w) <= 0.0;
            *along = locked.filter(|w| w.dot(b.p - a.p).abs() > 1e-6);
            if let ([v, w], None) = (&sides[..], locked)
                && [v, w].iter().all(|x| x.dot(u).abs() > 1e-4)
                && between(v) != between(w)
            {
                *along = Some(if between(v) { *v } else { *w });
            }
            let d = along.unwrap_or(u);
            *off = (p - mid) - d * (p - mid).dot(d);
        }
        What::Round { centre, rim, off, .. } => {
            let Some((r, _)) = app.doc.round_at(rim.p) else { return what };
            let n = (r.rim[1] - r.rim[0]).cross(r.rim[2] - r.rim[0]);
            if let Some(p) = app.onto(e, &Plane::new(centre.p, n)).filter(|p| p.distance(centre.p) > 1e-6) {
                *off = p - centre.p;
            }
        }
        _ => {}
    }
    what
}

/// The radius or diameter of a circle or arc, if it is round in the world.
fn round(app: &App, r: &Round, at: DVec3) -> Option<What> {
    let d = r.rim.map(|p| app.dist(p, r.centre));
    let even = d.iter().all(|x| (x - d[0]).abs() < 1e-5 * (1.0 + d[0]));
    let (centre, rim) = (Anchor::free(r.centre), Anchor::free(at));
    even.then(|| What::Round { centre, rim, off: at - r.centre, diameter: r.closed, text: String::new() })
}

impl Dimension {
    fn start(&mut self, app: &mut App, e: &Pointer) {
        // At a corner the dimensions that start there are in the way.
        if !e.snap.kind.point()
            && let Some(Item::Note(i)) = app.sign_at(e.pos)
            && let Some(n) = app.doc.notes.get(i as usize)
            && matches!(n.what, What::Linear { .. } | What::Round { .. })
        {
            let n = app.doc.note_placed(app.doc.active(), n);
            self.state = State::Place(n.what, Some(i));
            return;
        }
        // A circle is meant all along it, though most places there are corners or middles of its
        // sides. The ends of an arc are points like others.
        let found = app.doc.round_at(e.snap.p).filter(|(r, _)| r.closed || e.snap.kind != Kind::End);
        let edge = e.snap.via.edge.filter(|_| e.snap.kind == Kind::Edge && e.snap.via.guide.is_none());
        self.state = match (found.and_then(|(r, at)| round(app, &r, at)), edge) {
            (Some(what), _) => State::Place(what, None),
            (None, Some(ends)) => State::Place(linear(ends), None),
            _ => State::From(e.snap.p),
        };
    }
}

fn linear(ends: [DVec3; 2]) -> What {
    What::Linear { ends: ends.map(Anchor::free), off: DVec3::ZERO, along: None, text: String::new() }
}

impl Tool for Dimension {
    fn hint(&self) -> (&'static str, &'static str) {
        match &self.state {
            State::Idle => (
                "Kenarı, çemberi ya da iki noktayı tıkla · Var olan ölçüyü tıkla: yerini değiştir",
                "Click an edge, a circle or two points · An existing dimension: put it elsewhere",
            ),
            State::From(_) => ("İkinci noktayı tıkla", "Click the second point"),
            State::Place(What::Round { .. }, _) => ("Yerini tıkla · Ctrl: yarıçap / çap", "Click where it goes · Ctrl: radius / diameter"),
            State::Place(..) => ("Yerini tıkla · Ok tuşları: eksen boyunca ölç", "Click where it goes · Arrows: measure along an axis"),
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        match std::mem::take(&mut self.state) {
            State::Idle => self.start(app, e),
            State::From(a) if app.dist(a, e.snap.p) > 1e-5 => self.state = State::Place(linear([a, e.snap.p]), None),
            State::From(a) => self.state = State::From(a),
            State::Place(what, old) => {
                let what = towards(app, &what, e);
                app.lock = None;
                match old {
                    Some(i) => app.edit_doc(|d| {
                        if let Some(n) = d.notes.get_mut(i as usize) {
                            n.what = what;
                        }
                    }),
                    None => _ = app.put_note(Note::new(what)),
                }
            }
        }
    }
    fn release(&mut self, app: &mut App, e: &Pointer) {
        // An edge or a point can also be dragged to where the dimension goes, or to the next point.
        if e.dragged && self.busy() {
            self.press(app, e);
        }
    }
    fn ctrl(&mut self, _: &mut App) {
        if let State::Place(What::Round { diameter, .. }, _) = &mut self.state {
            *diameter = !*diameter;
        }
    }
    fn cancel(&mut self, _: &mut App) {
        self.state = State::Idle;
    }
    fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        match &self.state {
            State::Idle => app.mark_snap(p, e),
            State::From(a) => {
                app.seg(p, *a, e.snap.p, Stroke::new(1.3, eframe::egui::Color32::from_rgb(30, 32, 38)));
                app.measured(p, e, &app.unit.fmt(app.dist(*a, e.snap.p)));
                app.mark_snap(p, e);
            }
            State::Place(what, _) => app.preview_note(p, Note::new(towards(app, what, e))),
        }
    }
}
