//! Sweeping a face along edges.

use super::shape::{NEAR, near};
use super::still::Still;
use super::{Pointer, Tool, ToolInfo};
use crate::app::App;
use crate::app::selection::Parts;
use crate::model::{Model, Path, SweepError};
use crate::render::Item;
use eframe::egui::{Color32, Painter, Stroke};
use crate::geom::EPS;
use glam::DVec3;
use std::collections::{HashMap, HashSet, VecDeque};

pub static INFO: ToolInfo = ToolInfo {
    tr: "Yol İzle",
    en: "Follow Me",
    key: None,
    icon: |i| {
        i.fill(&[(3., 12.), (9., 12.), (9., 20.), (3., 20.)]);
        i.accent(&[(6., 12.), (6., 8.), (7.2, 5.4), (10., 4.), (19., 4.)]);
        i.accent(&[(15.5, 1.), (19., 4.), (15.5, 7.)]);
        i.line(&[(9., 20.), (13., 16.), (13., 10.)]);
        i.line(&[(9., 12.), (13., 10.), (21., 10.)]);
    },
    make: || Box::new(FollowMe::default()),
};

const RED: Color32 = Color32::from_rgb(225, 30, 40);

#[derive(Default)]
struct FollowMe {
    drag: Option<Drag>,
    /// The face and the whole path of the last sweep, for typing how far to go.
    last: Option<(u32, Path)>,
}

struct Drag {
    profile: u32,
    still: Still,
    /// Edges gone along so far, in order.
    trail: Vec<u32>,
    path: Option<Path>,
    /// What came of it.
    result: Result<(), SweepError>,
}

/// The part of a path that is `len` long in the world; `None` when it is not that long.
fn cut(app: &App, path: &Path, len: f64) -> Option<Path> {
    let n = path.points.len();
    let mut out = Path { points: vec![path.points[0]], ..Path::default() };
    let mut left = len;
    for (i, c) in path.curve.iter().enumerate() {
        let (a, b) = (path.points[i], path.points[(i + 1) % n]);
        let d = app.dist(a, b);
        out.curve.push(*c);
        if left < d - EPS {
            out.points.push(a.lerp(b, left / d));
            return Some(out);
        }
        left -= d;
        if left <= EPS {
            // All the way around is a closed path, not one that comes back.
            return Some(if path.closed && i + 1 == path.curve.len() { path.clone() } else { Path { points: [out.points, vec![b]].concat(), ..out } });
        }
        out.points.push(b);
    }
    None
}
fn length(app: &App, path: &Path) -> f64 {
    let n = path.points.len();
    (0..path.curve.len()).map(|i| app.dist(path.points[i], path.points[(i + 1) % n])).sum()
}

fn explain(app: &App, e: SweepError) -> &'static str {
    match e {
        SweepError::NoPath => app.t("Yol bulunamadı", "There is no path to follow"),
        SweepError::Forked => {
            app.t("Yol tek parça olmalı ve çatallanmamalı", "The path must be in one piece, without branches")
        }
        SweepError::Parallel => app.t(
            "Profil yola paralel: yolu kesen bir yüzey seç",
            "The profile is parallel to the path: pick a face that crosses it",
        ),
        SweepError::Tight => {
            app.t("Profil, yolun dönüşleri için fazla geniş", "The profile is too wide for the bends of the path")
        }
        SweepError::Twisted => app.t(
            "Bu kapalı yol profili dönmüş olarak geri getiriyor",
            "This closed path brings the profile back twisted",
        ),
    }
}

/// The path selected beforehand: edges, or else a face other than the profile.
fn selected(app: &App, profile: Option<u32>) -> Option<Result<Path, SweepError>> {
    let (p, m) = (Parts::of(&app.sel), &app.doc.model);
    if !p.edges.is_empty() {
        return Some(Path::along(m, &p.edges));
    }
    let mut faces = p.faces.into_iter().filter(|f| Some(*f) != profile);
    match (faces.next(), faces.next()) {
        (None, _) => None,
        (Some(f), None) => Path::around(m, f).map(Ok),
        _ => Some(Err(SweepError::Forked)),
    }
}

impl Drag {
    /// Goes along edges as far as the one under the pointer, or back to it.
    fn extend(&mut self, app: &App, e: &Pointer, edge: u32, p: DVec3) {
        let m = &self.still.doc.model;
        match self.trail.iter().position(|x| *x == edge) {
            Some(k) => self.trail.truncate(k + 1),
            None => {
                let on = way(m, self.profile, &self.trail, edge);
                let anew = way(m, self.profile, &[], edge);
                match (on, anew) {
                    // Right next to the trail it goes on, however far around that is by now.
                    (Some(on), Some(anew)) if on.len() > 1 && anew.len() < on.len() => self.trail = anew,
                    (Some(on), _) => self.trail.extend(on),
                    (None, anew) => self.trail = anew.unwrap_or(vec![edge]),
                }
            }
        }
        // Before its far end the last edge only counts up to the pointer.
        self.path = self.walked(|end| (!near(app, end, e, NEAR + 1.0)).then_some(p));
    }
    /// What was gone over, to its end also when the last edge only was in part. Typed lengths
    /// count along it.
    fn whole(&self) -> Option<Path> {
        self.walked(|_| None).or_else(|| self.path.clone())
    }
    /// The trail as a path. `stop` is given its far end, and may say where it ends instead.
    fn walked(&self, stop: impl Fn(DVec3) -> Option<DVec3>) -> Option<Path> {
        let m = &self.still.doc.model;
        let ends = |i: u32| m.edge(i).map(|x| [x.a, x.b]);
        let first = ends(*self.trail.first()?)?;
        let own: HashSet<u32> = m.face(self.profile)?.loops.iter().flatten().copied().collect();
        let mut v = match self.trail.get(1).and_then(|n| ends(*n)) {
            // The end that does not lead on to the second edge.
            Some(next) => *first.iter().find(|v| !next.contains(v))?,
            None => {
                let middle = own.iter().map(|&v| m.v(v)).sum::<DVec3>() / own.len() as f64;
                *first.iter().min_by(|a, b| {
                    let far = |v: u32| (!own.contains(&v), m.v(v).distance(middle));
                    let (a, b) = (far(**a), far(**b));
                    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
                })?
            }
        };
        let start = v;
        let mut path = Path { points: vec![m.v(v)], ..Default::default() };
        for (k, &i) in self.trail.iter().enumerate() {
            let x = m.edge(i)?;
            v = x.a ^ x.b ^ v;
            let last = k + 1 == self.trail.len();
            path.curve.push(if x.curve { x.group } else { 0 });
            if let Some(p) = stop(m.v(v)).filter(|_| last) {
                if p.distance(*path.points.last()?) < EPS {
                    path.curve.pop();
                } else {
                    path.points.push(p);
                }
            } else if last && v == start && path.points.len() > 2 {
                path.closed = true;
            } else {
                path.points.push(m.v(v));
            }
        }
        (path.points.len() > 1).then_some(path)
    }
    /// Shows the profile swept along the path.
    fn preview(&mut self, app: &mut App) {
        app.doc.model = self.still.doc.model.clone();
        self.result = match &self.path {
            Some(p) => {
                let xf = app.doc.xf();
                app.doc.model.follow(self.profile, p, &xf)
            }
            None => Err(SweepError::NoPath),
        };
        app.touch_model();
    }
}

/// Edges from the end of the trail, or from the profile, up to and including `goal`.
fn way(m: &Model, profile: u32, trail: &[u32], goal: u32) -> Option<Vec<u32>> {
    let own: HashSet<u32> = m.edges_of_face(profile).into_iter().collect();
    let mut at: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    for (i, e) in m.edges().filter(|(i, e)| e.visible() && !own.contains(i) && !trail.contains(i)) {
        at.entry(e.a).or_default().push((i, e.b));
        at.entry(e.b).or_default().push((i, e.a));
    }
    let from: Vec<u32> = match trail {
        [] => m.face(profile)?.loops.iter().flatten().copied().collect(),
        [one] => {
            let (e, f) = (m.edge(*one)?, m.face(profile)?);
            let away = [e.a, e.b].into_iter().filter(|v| !f.loops.iter().flatten().any(|w| w == v));
            away.collect()
        }
        [.., x, y] => {
            let (x, y) = (m.edge(*x)?, m.edge(*y)?);
            vec![if y.a == x.a || y.a == x.b { y.b } else { y.a }]
        }
    };
    let mut came: HashMap<u32, Option<(u32, u32)>> = from.iter().map(|v| (*v, None)).collect();
    let mut todo: VecDeque<u32> = from.into();
    while let Some(v) = todo.pop_front() {
        for &(i, w) in at.get(&v).into_iter().flatten() {
            if i == goal {
                let (mut out, mut v) = (vec![goal], v);
                while let Some((i, u)) = came[&v] {
                    out.push(i);
                    v = u;
                }
                out.reverse();
                return Some(out);
            }
            came.entry(w).or_insert_with(|| {
                todo.push_back(w);
                Some((i, v))
            });
        }
    }
    None
}

fn draw_path(app: &App, p: &Painter, path: &Path) {
    let n = path.points.len();
    for i in 0..path.curve.len() {
        app.seg(p, path.points[i], path.points[(i + 1) % n], Stroke::new(3.0, RED));
    }
}

impl FollowMe {
    fn offer(&mut self, app: &mut App, profile: u32, path: Option<Path>) {
        self.last = path.map(|p| (profile, p));
        app.offer_retype();
    }
    /// Goes along a path as far as typed, and commits that.
    fn go(&mut self, app: &mut App, profile: u32, path: &Path, text: &str) -> bool {
        let Some(len) = app.unit.parse(text).filter(|l| *l > EPS) else { return false };
        let Some(part) = cut(app, path, len) else {
            app.note = format!("{}: {}", app.t("Yol bu kadar uzun değil", "The path is not that long"), app.unit.fmt(length(app, path)));
            return false;
        };
        let (before, xf) = (app.doc.clone(), app.doc.xf());
        if let Err(err) = app.doc.model.follow(profile, &part, &xf) {
            app.note = explain(app, err).into();
            app.restore(before);
            return false;
        }
        app.commit(before);
        self.offer(app, profile, Some(path.clone()));
        true
    }
}

impl Tool for FollowMe {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.drag.is_none() {
            (
                "Profil yüzeyini tıkla · Önceden kenar ya da yüzey seçersen yol o olur",
                "Click the profile face · Edges or a face selected beforehand are the path",
            )
        } else {
            (
                "Kenarlar boyunca ilerle, bitirmek için tıkla ya da uzunluk yaz · Alt: yüzeyin çevresini yol yap",
                "Move along edges, click to finish or type a length · Alt: use the outline of a face as the path",
            )
        }
    }
    fn press(&mut self, app: &mut App, e: &Pointer) {
        if let Some(d) = self.drag.take() {
            match d.result {
                Ok(()) => {
                    let whole = d.whole();
                    app.commit(d.still.doc);
                    self.offer(app, d.profile, whole);
                }
                Err(err) => {
                    app.note = explain(app, err).into();
                    app.restore(d.still.doc);
                }
            }
            return;
        }
        let Some(profile) = app.face_at(e.pos) else { return app.hint_locked(e.pos) };
        let Some(path) = selected(app, Some(profile)) else {
            let still = Still::new(app);
            self.drag = Some(Drag { profile, still, trail: vec![], path: None, result: Err(SweepError::NoPath) });
            return;
        };
        let (before, xf) = (app.doc.clone(), app.doc.xf());
        match path.and_then(|p| app.doc.model.follow(profile, &p, &xf).map(|()| p)) {
            Ok(p) => {
                app.commit(before);
                self.offer(app, profile, Some(p));
            }
            Err(err) => app.note = explain(app, err).into(),
        }
    }
    fn moved(&mut self, app: &mut App, e: &Pointer) {
        let Some(d) = &mut self.drag else { return };
        let old = d.path.clone();
        if e.mods.alt {
            let face = d.still.surface(app, e, d.profile).and_then(|x| x.0);
            if let Some(f) = face {
                d.trail.clear();
                d.path = Path::around(&d.still.doc.model, f);
            }
        } else {
            let own: HashSet<u32> = d.still.doc.model.edges_of_face(d.profile).into_iter().collect();
            if let Some((i, p)) = d.still.edge(app, e, |i| !own.contains(&i)) {
                d.extend(app, e, i, p);
            }
        }
        if d.path != old {
            d.preview(app);
        }
    }
    fn typed(&mut self, app: &mut App, text: &str, _: &Pointer) -> bool {
        let Some(d) = self.drag.take() else { return false };
        let Some(whole) = d.whole() else {
            self.drag = Some(d);
            return false;
        };
        app.restore(d.still.doc.clone());
        let done = self.go(app, d.profile, &whole, text);
        if !done {
            self.drag = Some(d);
            self.drag.iter_mut().for_each(|d| d.preview(app));
        }
        done
    }
    fn retyped(&mut self, app: &mut App, text: &str) -> bool {
        let Some((profile, path)) = self.last.clone() else { return false };
        self.go(app, profile, &path, text)
    }
    fn cancel(&mut self, app: &mut App) {
        if let Some(d) = self.drag.take() {
            app.restore(d.still.doc);
        }
    }
    fn measure(&self) -> (&'static str, &'static str) {
        ("Uzunluk", "Length")
    }
    fn busy(&self) -> bool {
        self.drag.is_some()
    }
    fn overlay(&self, app: &App, p: &Painter, e: &Pointer) {
        let Some(d) = &self.drag else {
            if let Some(f) = app.face_at(e.pos) {
                app.tint_item(p, Item::Face(f));
            }
            return;
        };
        if let Some(path) = &d.path {
            draw_path(app, p, path);
            match d.result {
                Ok(()) => app.measured(p, e, &app.unit.fmt(length(app, path))),
                Err(err) => app.tip(p, e, explain(app, err)),
            }
        }
    }
    fn annotate(&self, app: &App, p: &Painter) {
        if self.drag.is_none()
            && let Some(Ok(path)) = selected(app, None)
        {
            draw_path(app, p, &path);
        }
    }
}
