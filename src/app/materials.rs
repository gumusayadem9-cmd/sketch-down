//! Choosing and changing materials; the panel is in `ui/panels/materials`.

use super::App;
use super::tools::paint;
use crate::look::Rgb;
use crate::material::picture::{MOST_BYTES, Picture, Refused};
use crate::material::{Id, Material, Paint, Texture, Uv, stock};
use crate::render::Item;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Default)]
pub struct Editor {
    /// Small pictures for the panel.
    thumbs: HashMap<Id, (Arc<Picture>, TextureHandle)>,
    /// The chosen material's details are shown.
    pub open: bool,
    /// Width and height change apart.
    pub uneven: bool,
    /// Number of undo steps while the same slider or text is still being changed.
    step: Option<usize>,
    /// What the document uses, as of this state of the scene.
    used: (u64, Vec<(Paint, usize)>),
}

impl App {
    pub fn rgb(&self, p: Paint) -> Option<Rgb> {
        match p {
            Paint::Plain(c) => Some(c),
            Paint::Material { id, .. } => self.doc.material(id).map(|m| m.color),
        }
    }
    pub fn take_paint(&mut self, p: Option<Paint>) {
        self.color = p.map(Paint::bare);
        self.source = None;
    }
    /// From the panel: paint with this from now on.
    pub fn choose_paint(&mut self, p: Option<Paint>) {
        self.take_paint(p);
        self.set_tool(&paint::INFO);
    }
    pub fn material_name(&self, m: &Material) -> String {
        let ready = stock::get(m.id).filter(|s| !self.turkish && s.name == m.name);
        ready.and_then(|s| stock::english(s.id)).map_or_else(|| m.name.clone(), str::to_owned)
    }
    pub fn paints_in_use(&mut self) -> Vec<(Paint, usize)> {
        if self.materials.used.0 != self.rev {
            self.materials.used = (self.rev, self.doc.paints());
        }
        self.materials.used.1.clone()
    }
    pub fn thumb(&mut self, ctx: &Context, m: &Material) -> Option<TextureHandle> {
        const SIDE: usize = 48;
        let image = &m.texture.as_ref()?.image;
        if let Some((of, t)) = self.materials.thumbs.get(&m.id)
            && Arc::ptr_eq(of, image)
        {
            return Some(t.clone());
        }
        let px = image.pixels(SIDE as u32, SIDE as u32)?;
        let t = ctx.load_texture("material", ColorImage::from_rgba_unmultiplied([SIDE; 2], &px), TextureOptions::LINEAR);
        self.materials.thumbs.insert(m.id, (image.clone(), t.clone()));
        Some(t)
    }

    /// Ends the undo step that a slider or a text field keeps open.
    pub fn settle_material(&mut self, ctx: &Context) {
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.materials.step = None;
        }
    }
    /// Changes the chosen material wherever it is used. A plain colour becomes a material first.
    pub fn change_material(&mut self, f: impl FnOnce(&mut Material)) {
        let Some(p) = self.color else { return };
        if self.materials.step != Some(self.undo.len()) || !self.redo.is_empty() {
            self.cancel();
            self.commit(self.doc.clone());
            self.materials.step = Some(self.undo.len());
        }
        let id = match p {
            Paint::Plain(c) => {
                let id = self.add_material(Material::new(self.doc.materials.free_name(self.t("Renk", "Colour")), c));
                self.doc.repaint(p, Some(Paint::of(id)));
                self.take_paint(Some(Paint::of(id)));
                id
            }
            Paint::Material { id, .. } => id,
        };
        self.doc.change_material(id, f);
        self.unsaved_change();
        self.touch();
    }
    fn add_material(&mut self, m: Material) -> Id {
        let id = m.id;
        Arc::make_mut(&mut self.doc.materials).add(Arc::new(m));
        id
    }
    /// A new one like the chosen one, ready to be changed.
    pub fn new_material(&mut self) {
        self.cancel();
        let like = self.color.and_then(Paint::id).and_then(|id| self.doc.material(id)).cloned();
        let name = like.as_ref().map_or_else(|| self.t("Malzeme", "Material").to_owned(), |m| self.material_name(m));
        let mut m = Material::new(self.doc.materials.free_name(&name), self.color.and_then(|c| self.rgb(c)).unwrap_or([200; 3]));
        if let Some(l) = like {
            (m.alpha, m.texture) = (l.alpha, l.texture.clone());
        }
        self.commit(self.doc.clone());
        let id = self.add_material(m);
        self.choose_paint(Some(Paint::of(id)));
        self.materials.open = true;
    }
    /// What was painted with it becomes unpainted.
    pub fn delete_paint(&mut self, p: Paint) {
        self.cancel();
        self.edit_doc(|d| match p.id() {
            Some(id) => d.drop_material(id),
            None => d.repaint(p, None),
        });
        if self.color == Some(p.bare()) {
            self.take_paint(None);
        }
    }
    pub fn select_paint(&mut self, p: Paint) {
        self.cancel();
        let is = |c: Option<Paint>| c.is_some_and(|c| c.bare() == p.bare());
        let faces = self.doc.model.faces().filter(|(_, f)| f.color.any().any(|c| is(Some(c))) && self.sees_face(f)).map(|f| Item::Face(f.0));
        let insts = self.doc.insts.iter().enumerate().filter(|(_, i)| is(i.color)).map(|(i, _)| Item::Inst(i as u32));
        self.sel = faces.chain(insts).collect();
        self.touch_model();
    }
    pub fn drop_unused_materials(&mut self) {
        self.cancel();
        self.edit_doc(crate::doc::Doc::drop_unused_materials);
    }

    fn read_picture(&mut self, path: &Path) -> Option<Arc<Picture>> {
        let read = || {
            if std::fs::metadata(path).map_err(|_| Refused::Unreadable)?.len() > MOST_BYTES as u64 {
                return Err(Refused::TooLarge);
            }
            let bytes = std::fs::read(path).map_err(|_| Refused::Unreadable)?;
            Picture::new(&path.file_name().unwrap_or_default().to_string_lossy(), bytes)
        };
        match read() {
            Ok(image) => return Some(Arc::new(image)),
            Err(Refused::TooLarge) => self.note = self.t("Resim çok büyük", "The picture is too large").into(),
            Err(Refused::Unreadable) => {
                self.note = self.t("Resim okunamadı (PNG ya da JPEG olmalı)", "Could not read the picture (PNG or JPEG)").into();
            }
        }
        None
    }
    /// Gives the chosen material a picture from a file.
    pub fn load_picture(&mut self, path: &Path) {
        let Some(image) = self.read_picture(path) else { return };
        if self.color.is_none() {
            self.new_material();
        }
        self.materials.step = None;
        self.change_material(|m| {
            let width = m.texture.as_ref().map_or(1.0, |t| t.size[0]);
            m.color = image.average;
            m.texture = Some(Texture::new(image, width));
        });
        self.materials.step = None;
    }
    /// A new material that shows a picture, ready to paint with.
    pub fn picture_material(&mut self, path: &Path) {
        self.cancel();
        let Some(image) = self.read_picture(path) else { return };
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut m = Material::new(self.doc.materials.free_name(&name), image.average);
        m.texture = Some(Texture::new(image, 1.0));
        self.commit(self.doc.clone());
        let id = self.add_material(m);
        self.choose_paint(Some(Paint::of(id)));
    }
    pub fn ask_picture(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("PNG, JPEG", &["png", "jpg", "jpeg"]).pick_file() {
            self.load_picture(&p);
        }
    }

    // ---- where pictures lie ------------------------------------------------------

    /// Whether the viewer is behind a face of the active model.
    pub fn sees_back(&self, f: u32) -> bool {
        let (m, fr) = (&self.doc.model, self.frame());
        m.face(f).is_some_and(|f| {
            let to = if self.camera.parallel() { -self.camera.forward() } else { self.camera.eye - fr.world(m.v(f.loops[0][0])) };
            fr.normal(f.n).dot(to) < 0.0
        })
    }
    /// Paints one side of the selected faces.
    pub fn paint_selected(&mut self, back: bool) {
        self.cancel();
        let (faces, c) = (self.selected_faces(), self.color);
        self.edit_doc(|d| d.paint_sides(&faces.into_iter().map(|f| (f, back)).collect(), c, None));
    }
    /// The single selected face, if the side in view shows a picture.
    pub fn papered(&self) -> Option<(u32, Uv)> {
        let mut it = self.sel.iter().filter_map(|i| if let Item::Face(f) = i { Some(*f) } else { None });
        let (Some(f), None) = (it.next(), it.next()) else { return None };
        let back = self.sees_back(f);
        let id = self.doc.model.face(f)?.color.on(back)?.id()?;
        self.doc.materials.get(id)?.texture.as_ref()?;
        Some((f, self.doc.model.uv_of(f, back)?))
    }
    /// Changes where the picture on the selected face lies.
    pub fn lay_picture(&mut self, f: impl FnOnce(Uv, glam::DVec3) -> Uv) {
        let Some((i, uv)) = self.papered() else { return };
        self.cancel();
        let back = self.sees_back(i);
        self.edit(|m| {
            let Some((n, c)) = m.face(i).and_then(|x| Some((if back { -x.n } else { x.n }, x.color.on(back)?))) else { return };
            m.paint_side(i, back, Some(c.placed(f(uv, n))));
        });
    }
}
