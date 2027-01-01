//! The application: its state, and what happens each frame.
//!
//! `tools` holds one file per tool, `commands` everything in menus and shortcuts,
//! `ui` the panels around the viewport. See docs/MIMARI.md.

mod cage;
mod clipboard;
mod commands;
#[cfg(test)]
mod draw_tests;
mod files;
mod grab;
mod groups;
mod history;
mod infer;
mod input;
mod marks;
mod selection;
mod snap;
#[cfg(test)]
mod tests;
mod tools;
mod ui;
mod viewport;
mod visibility;

use crate::camera::Camera;
use crate::doc::{Clip, Doc};
use crate::render::{Item, Renderer, Scene};
use crate::units::Unit;
use eframe::egui::{self, Color32, Modifiers, Pos2, Rect, vec2};
use eframe::glow;
use files::Pending;
use glam::DVec3;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tools::{Tool, ToolInfo, rect};

const PREVIEW: Color32 = Color32::from_rgb(30, 32, 38);

pub struct App {
    doc: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    /// The newest undo step is a tool's operation whose value may still be retyped.
    retypable: bool,
    sel: HashSet<Item>,
    /// What was cut or copied last, possibly from another file.
    clip: Option<Arc<Clip>>,

    tools: Vec<(&'static ToolInfo, Box<dyn Tool>)>,
    /// Index of the tool in use.
    active: usize,
    /// Axis chosen with an arrow key.
    lock: Option<usize>,
    infer: infer::Infer,
    /// The measurement being typed.
    typed: String,
    /// Where the current press began, if in the viewport.
    press: Option<Pos2>,
    /// Modifiers that were down in the last frame.
    mods: Modifiers,
    /// Ctrl went down while no operation was running, and nothing else happened since.
    ctrl_tap: bool,
    /// Ctrl has been passed to the running operation since it went down.
    ctrl_ran: bool,
    /// Alt went down, and nothing else happened since.
    alt_tap: bool,
    /// Paint colour; `None` removes paint.
    color: Option<[u8; 3]>,

    /// In the world, whichever group is being edited.
    camera: Camera,
    /// World point the view turns around.
    pivot: DVec3,
    rect: Rect,
    /// The active model, and everything around it.
    scene: Arc<Scene>,
    rest: Arc<Scene>,
    rev: u64,
    /// The scenes no longer match the document.
    stale: bool,
    stale_rest: bool,
    volume: Option<f64>,
    /// Smooth surfaces of the active model, found when first needed.
    units: OnceCell<selection::Surfaces>,
    /// Absent in tests, which have no window.
    renderer: Option<Arc<Mutex<Renderer>>>,

    path: Option<PathBuf>,
    dirty: bool,
    pending: Option<Pending>,
    quitting: bool,
    /// Message shown instead of the tool's hint.
    note: String,
    title: String,
    turkish: bool,
    unit: Unit,
    grid: bool,
    /// Show hidden and soft geometry, so that it can be picked.
    show_hidden: bool,
    help: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Result<Self, String> {
        let gl = cc.gl.as_ref().ok_or("OpenGL is not available")?;
        cc.egui_ctx.set_theme(egui::Theme::Light);
        let mut app = Self::with_renderer(Some(Arc::new(Mutex::new(Renderer::new(gl)?))));
        if let Some(p) = path {
            app.load(p);
        }
        Ok(app)
    }

    fn with_renderer(renderer: Option<Arc<Mutex<Renderer>>>) -> Self {
        let mut app = Self {
            doc: Doc::default(),
            undo: vec![],
            redo: vec![],
            retypable: false,
            sel: HashSet::new(),
            clip: None,
            tools: Self::all_tools(),
            active: 0,
            lock: None,
            infer: infer::Infer::default(),
            typed: String::new(),
            press: None,
            mods: Modifiers::NONE,
            ctrl_tap: false,
            ctrl_ran: false,
            alt_tap: false,
            color: Some(ui::panels::palette::DEFAULT),
            camera: Camera::default(),
            pivot: DVec3::ZERO,
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)),
            scene: Arc::default(),
            rest: Arc::default(),
            rev: 0,
            stale: true,
            stale_rest: true,
            volume: None,
            units: OnceCell::new(),
            renderer,
            path: None,
            dirty: false,
            pending: None,
            quitting: false,
            note: String::new(),
            title: String::new(),
            turkish: true,
            unit: Unit::M,
            grid: true,
            show_hidden: false,
            help: false,
        };
        app.set_tool(&rect::INFO);
        app
    }

    /// Picks the text for the chosen language.
    fn t(&self, tr: &'static str, en: &'static str) -> &'static str {
        if self.turkish { tr } else { en }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools").resizable(false).exact_size(84.0).show(ui, |ui| self.toolbar(ui));
        egui::Panel::right("side").resizable(false).exact_size(200.0).show(ui, |ui| self.side(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.viewport(ui));
        self.dialogs(&ctx);

        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let title = format!("{}{} — sketch-down", if self.dirty { "● " } else { "" }, name.as_deref().unwrap_or(self.t("Adsız", "Untitled")));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let (Some(gl), Some(r)) = (gl, &self.renderer)
            && let Ok(r) = r.lock()
        {
            r.destroy(gl);
        }
    }
}
