//! Materials: what a face can be painted with, and how a picture lies on it.
//!
//! A `Paint` is small and sits on faces and instances; it either is a colour or names a
//! `Material` of the document. Pictures stay in their PNG or JPEG form and are decoded
//! only to be shown.

pub mod picture;
pub mod stock;

use crate::geom::{Basis, Plane};
use crate::look::Rgb;
use glam::{DAffine3, DMat3, DVec2, DVec3};
pub use picture::Picture;
use serde::{Deserialize, Serialize};
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;

/// Random, so that materials pasted from another file never meet a different one of the same number.
pub type Id = u64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Paint {
    Plain(Rgb),
    Material {
        #[serde(rename = "mat")]
        id: Id,
        /// Where its picture lies; absent means aligned with the axes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uv: Option<Uv>,
    },
}

impl From<Rgb> for Paint {
    fn from(c: Rgb) -> Self {
        Self::Plain(c)
    }
}

impl Paint {
    pub fn of(id: Id) -> Self {
        Self::Material { id, uv: None }
    }
    /// The same wherever its picture lies, for comparing.
    pub fn bare(self) -> Self {
        match self {
            Self::Plain(_) => self,
            Self::Material { id, .. } => Self::of(id),
        }
    }
    pub fn id(self) -> Option<Id> {
        if let Self::Material { id, .. } = self { Some(id) } else { None }
    }
    pub fn uv(self) -> Option<Uv> {
        if let Self::Material { uv, .. } = self { uv } else { None }
    }
    /// A plain colour has no picture to place.
    pub fn placed(self, uv: Uv) -> Self {
        self.id().map_or(self, |id| Self::Material { id, uv: Some(uv) })
    }
    /// How it looks on a face after the face was moved.
    pub fn moved(self, by: &DAffine3) -> Self {
        self.uv().and_then(|uv| uv.moved(by)).map_or(self, |uv| self.placed(uv))
    }
    /// Whether two coplanar faces would look like one.
    pub fn joins(a: Option<Self>, b: Option<Self>, n: DVec3) -> bool {
        let (Some(x), Some(y)) = (a, b) else { return a == b };
        if x.bare() != y.bare() {
            return false;
        }
        let [x, y] = [x, y].map(|p| p.uv().unwrap_or_else(|| Uv::aligned(n)).on(n));
        x.u.iter().chain(&x.v).zip(y.u.iter().chain(&y.v)).all(|(a, b)| (a - b).abs() < 1e-6)
    }
}

/// Places a picture: two linear functions of the position that give the distance along
/// the picture's width and height, in metres of the picture at its own size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Uv {
    /// Three factors and a constant.
    pub u: [f64; 4],
    pub v: [f64; 4],
    /// Painting on from this face throws the picture straight onto others instead of bending it round corners.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub projected: bool,
}

fn row(d: DVec3, c: f64) -> [f64; 4] {
    [d.x, d.y, d.z, c]
}
fn dir(r: [f64; 4]) -> DVec3 {
    DVec3::new(r[0], r[1], r[2])
}

impl Uv {
    /// Level and upright on walls, along X and Y on floors.
    pub fn aligned(n: DVec3) -> Self {
        let b = Basis::new(DVec3::ZERO, n);
        Self { u: row(b.u, 0.0), v: row(b.v, 0.0), projected: false }
    }
    pub fn at(&self, p: DVec3) -> DVec2 {
        DVec2::new(dir(self.u).dot(p) + self.u[3], dir(self.v).dot(p) + self.v[3])
    }
    /// This, unless it would smear into streaks on a face with this normal.
    pub fn on(self, n: DVec3) -> Self {
        let (u, v) = (dir(self.u), dir(self.v));
        if (u.cross(v).dot(n)).abs() > 0.02 * u.length() * v.length() && self.finite() {
            self
        } else {
            Self { projected: self.projected, ..Self::aligned(n) }
        }
    }
    fn finite(&self) -> bool {
        self.u.iter().chain(&self.v).all(|x| x.is_finite())
    }
    /// Follows something that `by` moves.
    pub fn moved(self, by: &DAffine3) -> Option<Self> {
        let back = by.inverse();
        let turn = |r: [f64; 4]| row(back.matrix3.transpose() * dir(r), r[3] + dir(r).dot(back.translation));
        let uv = Self { u: turn(self.u), v: turn(self.v), ..self };
        uv.finite().then_some(uv)
    }
    /// The position on the plane where the picture has the given coordinates.
    pub fn point(&self, uv: DVec2, pl: &Plane) -> Option<DVec3> {
        let m = DMat3::from_cols(dir(self.u), dir(self.v), pl.n).transpose();
        let p = (m.determinant().abs() > 1e-12).then(|| m.inverse() * DVec3::new(uv.x - self.u[3], uv.y - self.v[3], pl.d));
        p.filter(|p| p.is_finite())
    }
    /// Maps three points to three places on the picture.
    pub fn through(p: [DVec3; 3], at: [DVec2; 3]) -> Option<Self> {
        let (a, b) = (p[1] - p[0], p[2] - p[0]);
        let n = a.cross(b);
        if n.length() < 1e-12 * a.length() * b.length() || n == DVec3::ZERO {
            return None;
        }
        let m = DMat3::from_cols(a, b, n.normalize()).transpose().inverse();
        let f = |k: usize| {
            let g = m * DVec3::new(at[1][k] - at[0][k], at[2][k] - at[0][k], 0.0);
            row(g, at[0][k] - g.dot(p[0]))
        };
        let uv = Self { u: f(0), v: f(1), projected: false };
        uv.finite().then_some(uv)
    }
    /// Turned, sized and shifted on a face with normal `to` as this is on one with normal `from`.
    pub fn transferred(self, from: DVec3, to: DVec3) -> Self {
        let (a, b) = (Basis::new(DVec3::ZERO, from), Basis::new(DVec3::ZERO, to));
        let f = |r: [f64; 4]| row(b.u * dir(r).dot(a.u) + b.v * dir(r).dot(a.v), r[3]);
        Self { u: f(self.u), v: f(self.v), ..self }
    }
    /// The picture bent round the line through `o` along `d` from a face with normal `from` to one with `to`.
    pub fn bent(self, o: DVec3, d: DVec3, from: DVec3, to: DVec3) -> Self {
        let d = d.normalize();
        // Turning `from` into `to` carries the first face's surroundings onto the second.
        let angle = from.cross(to).dot(d).atan2(from.dot(to));
        let about = DAffine3::from_translation(o) * DAffine3::from_axis_angle(d, angle) * DAffine3::from_translation(-o);
        self.moved(&about).unwrap_or(self)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(from = "MaterialFile")]
pub struct Material {
    pub id: Id,
    pub name: String,
    /// The average colour when there is a picture.
    pub color: Rgb,
    /// 255 is opaque.
    #[serde(skip_serializing_if = "opaque")]
    pub alpha: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<Texture>,
}

fn opaque(a: &u8) -> bool {
    *a == 255
}

#[derive(Clone, Debug, Serialize)]
pub struct Texture {
    /// What one copy of the picture measures, in metres.
    pub size: [f64; 2],
    #[serde(serialize_with = "through")]
    pub image: Arc<Picture>,
}

fn through<S: serde::Serializer>(p: &Arc<Picture>, s: S) -> Result<S::Ok, S::Error> {
    p.serialize(s)
}

impl Texture {
    /// At its own proportions.
    pub fn new(image: Arc<Picture>, width: f64) -> Self {
        Self { size: [width, width * image.size[1] as f64 / image.size[0] as f64], image }
    }
}

/// A damaged picture must not keep a file from opening: the colour remains.
#[derive(Deserialize)]
struct MaterialFile {
    id: Id,
    name: String,
    color: Rgb,
    alpha: Option<u8>,
    texture: Option<TextureFile>,
}
#[derive(Deserialize)]
struct TextureFile {
    size: [f64; 2],
    image: picture::File,
}

impl From<MaterialFile> for Material {
    fn from(f: MaterialFile) -> Self {
        let sound = |s: [f64; 2]| s.iter().all(|x| (1e-4..=1e6).contains(x));
        let texture = f.texture.filter(|t| sound(t.size));
        let texture = texture.and_then(|t| Some(Texture { size: t.size, image: Arc::new(t.image.open().ok()?) }));
        Self { id: f.id, name: f.name, color: f.color, alpha: f.alpha.unwrap_or(255), texture }
    }
}

impl Material {
    pub fn new(name: String, color: Rgb) -> Self {
        Self { id: new_id(), name, color, alpha: 255, texture: None }
    }
    /// Shown by blending rather than covering what is behind.
    pub fn see_through(&self) -> bool {
        self.alpha < 255 || self.texture.as_ref().is_some_and(|t| t.image.clear)
    }
}

pub fn new_id() -> Id {
    loop {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos()));
        // Small numbers belong to the ready-made materials.
        match h.finish() {
            id if id > stock::LAST => return id,
            _ => {}
        }
    }
}

/// What a file may bring along.
const MOST: usize = 4096;

/// The materials of a document. Cheap to clone: everything inside is shared.
#[derive(Clone, Debug, Default)]
pub struct Materials(Vec<Arc<Material>>);

impl Materials {
    pub fn from_file(list: Vec<Material>) -> Result<Self, String> {
        if list.len() > MOST {
            return Err("too many materials".into());
        }
        let mut m = Self::default();
        list.into_iter().for_each(|x| m.add(Arc::new(x)));
        Ok(m)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Material>> {
        self.0.iter()
    }
    pub fn index(&self, id: Id) -> Option<usize> {
        self.0.iter().position(|m| m.id == id)
    }
    pub fn get(&self, id: Id) -> Option<&Arc<Material>> {
        self.0.iter().find(|m| m.id == id)
    }
    /// Keeps what is already there under the same number.
    pub fn add(&mut self, m: Arc<Material>) {
        if self.get(m.id).is_none() {
            self.0.push(m);
        }
    }
    pub fn change(&mut self, id: Id, f: impl FnOnce(&mut Material)) {
        if let Some(m) = self.0.iter_mut().find(|m| m.id == id) {
            f(Arc::make_mut(m));
        }
    }
    pub fn retain(&mut self, f: impl FnMut(&Arc<Material>) -> bool) {
        self.0.retain(f);
    }
    /// Those with pictures, in the order the renderer numbers them in.
    pub fn textured(&self) -> impl Iterator<Item = (Id, &Texture)> {
        self.0.iter().filter_map(|m| Some((m.id, m.texture.as_ref()?)))
    }
    /// Number of a material's picture, from 1; 0 without one.
    pub fn picture(&self, id: Id) -> u32 {
        self.textured().position(|t| t.0 == id).map_or(0, |i| i as u32 + 1)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Plain colour of a paint; a material that is missing looks unpainted.
    pub fn rgb(&self, p: Paint) -> Option<Rgb> {
        match p {
            Paint::Plain(c) => Some(c),
            Paint::Material { id, .. } => self.get(id).map(|m| m.color),
        }
    }
    /// "Renk" → "Renk 2", unless it is free as it is.
    pub fn free_name(&self, stem: &str) -> String {
        let free = |n: &String| self.0.iter().all(|m| m.name != *n);
        std::iter::once(stem.to_owned()).chain((2..).map(|k| format!("{stem} {k}"))).find(free).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DQuat, dvec2, dvec3};

    fn close(a: DVec2, b: DVec2) {
        assert!(a.distance(b) < 1e-9, "{a} {b}");
    }

    #[test]
    fn pictures_follow_what_they_are_on() {
        let uv = Uv::aligned(dvec3(0.6, -0.8, 0.));
        let p = dvec3(1., 2., 3.);
        // Upright on a wall.
        assert!(uv.at(p + DVec3::Z).y - uv.at(p).y > 0.999);
        for by in [
            DAffine3::from_translation(dvec3(4., -1., 0.3)),
            DAffine3::from_scale_rotation_translation(dvec3(-2., 1., 0.5), DQuat::from_rotation_x(0.7), dvec3(1., 2., 3.)),
        ] {
            close(uv.moved(&by).unwrap().at(by.transform_point3(p)), uv.at(p));
        }
        assert!(uv.moved(&DAffine3::from_scale(dvec3(1., 1., 0.))).is_none());
    }

    #[test]
    fn three_points_fix_a_picture() {
        let p = [dvec3(1., 0., 2.), dvec3(3., 1., 2.), dvec3(0., 2., 5.)];
        let at = [dvec2(0.2, 0.3), dvec2(1.5, -2.), dvec2(7., 0.25)];
        let uv = Uv::through(p, at).unwrap();
        (0..3).for_each(|i| close(uv.at(p[i]), at[i]));
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        let back = uv.point(at[1], &Plane::new(p[0], n)).unwrap();
        assert!(back.distance(p[1]) < 1e-9);
        assert!(Uv::through([p[0], p[1], p[0].lerp(p[1], 2.)], at).is_none());
        assert!(Uv::through([p[0]; 3], at).is_none());
    }

    #[test]
    fn bending_round_a_corner_is_seamless() {
        // From the front of a box round its right edge.
        let (front, right) = (dvec3(0., -1., 0.), dvec3(1., 0., 0.));
        let (o, d) = (dvec3(2., 0., 0.), DVec3::Z);
        let uv = Uv::aligned(front);
        for d in [d, -d] {
            let bent = uv.bent(o, d, front, right);
            close(bent.at(o + DVec3::Z * 0.7), uv.at(o + DVec3::Z * 0.7));
            // One metre on behind the corner is one metre on in the picture.
            close(bent.at(o + DVec3::Y), uv.at(o + DVec3::X));
        }
        // Nothing smears where the picture is seen edge on.
        assert_eq!(uv.on(right), Uv::aligned(right));
        assert_eq!(uv.on(front), uv);
        let turned = Uv { u: row(DVec3::Z, 0.5), v: row(DVec3::NEG_X, 0.), projected: false };
        assert_eq!(turned.transferred(front, front), turned);
        close(turned.transferred(front, right).at(dvec3(9., 0., 1.)), dvec2(1.5, 0.));
    }

    #[test]
    fn paints_keep_their_old_form_in_files() {
        for (p, s) in [
            (Paint::Plain([1, 2, 3]), "[1,2,3]".to_owned()),
            (Paint::of(u64::MAX), format!("{{\"mat\":{}}}", u64::MAX)),
        ] {
            assert_eq!(serde_json::to_string(&p).unwrap(), s);
            assert_eq!(serde_json::from_str::<Paint>(&s).unwrap(), p);
        }
        let p = Paint::of(9).placed(Uv::aligned(DVec3::X));
        assert_eq!(serde_json::from_str::<Paint>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
        assert!(Paint::joins(Some(p), Some(Paint::of(9)), DVec3::X));
        assert!(!Paint::joins(Some(p), None, DVec3::X));
        assert!(serde_json::from_str::<Paint>("\"red\"").is_err());
    }

    #[test]
    fn a_damaged_picture_leaves_the_colour() {
        let s = r#"{"id":5,"name":"x","color":[9,8,7],"texture":{"size":[1,1],"image":{"name":"a.png","data":"AAAA"}}}"#;
        let m: Material = serde_json::from_str(s).unwrap();
        assert!(m.texture.is_none() && m.color == [9, 8, 7] && m.alpha == 255);
        let good = (*stock::all()[0]).clone();
        let back: Material = serde_json::from_str(&serde_json::to_string(&good).unwrap()).unwrap();
        assert_eq!(back.texture.unwrap().image.bytes, good.texture.unwrap().image.bytes);
    }
}
