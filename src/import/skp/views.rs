//! The scenes of a .skp file and how it was last looked at.

use super::build::{Builder, Target, point};
use super::{Loss, Report, clean};
use crate::camera::{Camera, FOV_RANGE, Projection};
use crate::doc::{Doc, Hidden};
use crate::look::{Look, Style};
use crate::page::{Page, free_name};
use glam::DVec3;
use openskp::Vec3;
use openskp::model::{Page as Scene, SkpModel, ViewCamera};
use std::collections::{HashMap, HashSet};

const MOST_PAGES: usize = 1000;
/// Numbers of hidden things over all scenes; more would only make the document slow.
const MOST_HIDDEN: usize = 2_000_000;

/// Right and up on the screen.
pub fn screen(c: &ViewCamera) -> [DVec3; 2] {
    let ahead = DVec3::from_array(c.target) - DVec3::from_array(c.eye);
    let right = ahead.cross(DVec3::from_array(c.up)).normalize_or(DVec3::X);
    [right, right.cross(ahead).normalize_or(DVec3::Z)]
}

/// A camera here keeps the horizon level. The second value tells whether it was so.
fn camera(eye: Vec3, target: Vec3, up: Vec3, fov: f64, parallel: Option<f64>, moved: DVec3) -> Option<(Camera, bool)> {
    let d = (DVec3::from_array(target) - DVec3::from_array(eye)).try_normalize()?;
    let up = DVec3::from_array(up);
    let across = d.truncate().length();
    // Straight up or down the top of the picture tells where it is turned to.
    let yaw = if across > 1e-6 { d.y.atan2(d.x) } else { (up * -d.z.signum()).y.atan2((up * -d.z.signum()).x) };
    let mut c = Camera { eye: point(eye) + moved, yaw, pitch: d.z.atan2(across), ..Camera::default() };
    c.fov = if fov.is_finite() { fov.clamp(*FOV_RANGE.start(), *FOV_RANGE.end()) } else { c.fov };
    if let Some(h) = parallel {
        c.projection = Projection::Parallel;
        c.height = (h * super::paint::INCH).clamp(1e-3, 1e6);
    }
    let level = up.try_normalize().is_none_or(|u| u.dot(c.right()).abs() < 0.01);
    (c == c.or_default()).then_some((c, level))
}

/// Adds scenes and the last view. Everything else must be in the document already.
pub fn add(doc: &mut Doc, m: &SkpModel, b: &Builder, version: u32, report: &mut Report) {
    let mut style = Style::default();
    for (to, from) in [(&mut style.front, m.face_front_color), (&mut style.back, m.face_back_color)] {
        *to = from.unwrap_or(*to);
    }
    let look = Look { style, ..Look::default() };
    let last = m.camera.as_ref().and_then(|c| camera(c.eye, c.target, c.up, c.fov, c.parallel.then_some(c.ortho_height), b.moved));
    report.add(Loss::Rolled, last.is_some_and(|c| !c.1) as usize);
    let last = last.map(|c| c.0);

    let now = doc.hidden();
    let off = |p: &Scene| {
        let named = p.hidden_layers.iter().filter_map(|n| b.tags.get(n)).copied().filter(|t| *t > 0);
        [named.collect(), doc.tags.folders.iter().filter(|f| !f.visible).map(|f| f.id).collect()]
    };
    let mut pages: Vec<Page> = vec![];
    let mut room = MOST_HIDDEN;
    for p in m.pages.iter().take(MOST_PAGES) {
        let own = p.eye.zip(p.target).filter(|_| p.use_camera() != Some(false));
        let own = own.and_then(|(e, t)| camera(e, t, p.up.unwrap_or([0.0, 0.0, 1.0]), p.fov, p.parallel.then_some(p.ortho_height), b.moved));
        report.add(Loss::Rolled, own.is_some_and(|c| !c.1) as usize);
        let name = clean(&p.name);
        // Only since 2017 the file tells which things a scene hides.
        let hides = p.use_hidden_geometry() == Some(true) || p.use_hidden_objects() == Some(true);
        let hidden = (hides && version >= 2017).then(|| hidden(&now, p, b));
        let size = hidden.iter().flatten().map(|h| h.edges.len() + h.faces.len() + h.insts.len() + 1).sum();
        let fits = room.checked_sub(size);
        room = fits.unwrap_or(room);
        pages.push(Page {
            axes: None,
            name: if name.is_empty() { free_name(&pages, "Sahne") } else { name },
            camera: own.map(|c| c.0).or(last).unwrap_or_default(),
            look,
            off: (p.use_hidden_layers() != Some(false)).then(|| off(p)),
            hidden: hidden.filter(|_| fits.is_some()),
            cuts: (p.use_section_planes() == Some(true) && version > super::LAST_OLD).then(|| {
                // The scene tells which one cuts on the outermost level; further in they stay.
                let top = doc.sections.cutting().map(|s| s.id);
                let inner = doc.cuts().into_iter().filter(|id| Some(*id) != top);
                inner.chain(p.active_section_plane_id.and_then(|i| b.planes.get(&i)).copied()).collect()
            }),
        });
    }
    report.add(Loss::Scenes, m.pages.len().saturating_sub(MOST_PAGES));
    doc.set_pages(pages, last.map(|camera| Page { camera, look, ..Page::default() }));
}

/// What a scene hides: it lists all of it for the outermost level, and adds to what is
/// hidden anyway further in.
fn hidden(now: &[Hidden], p: &Scene, b: &Builder) -> Vec<Hidden> {
    let mut all: HashMap<usize, Hidden> = now.iter().map(|h| (h.def, if h.def == 0 { Hidden::default() } else { h.clone() })).collect();
    let ids: HashSet<i64> = p.hidden_entity_ids.iter().copied().collect();
    for (_, def, t) in b.found.iter().filter(|f| ids.contains(&f.0)) {
        let Some(h) = all.get_mut(def) else { continue };
        match t {
            Target::Edge(n) => h.edges.push(*n),
            Target::Face(n) => h.faces.push(*n),
            Target::Inst(n) => h.insts.push(*n),
            Target::Plane(n) => h.planes.push(*n),
        }
    }
    let mut all: Vec<Hidden> = all.into_values().collect();
    all.sort_unstable_by_key(|h| h.def);
    for l in all.iter_mut().flat_map(|h| [&mut h.edges, &mut h.faces, &mut h.insts, &mut h.planes]) {
        l.sort_unstable();
        l.dedup();
    }
    all
}
