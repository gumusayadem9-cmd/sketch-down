//! The application: its state, and what happens each frame.
//!
//! `tools` holds one file per tool, `commands` everything in menus and shortcuts,
//! `ui` the panels around the viewport. See docs/MIMARI.md.

mod cage;
mod clipboard;
mod commands;
#[cfg(test)]
mod cut_tests;
mod cutting;
#[cfg(test)]
mod draw_tests;
mod entities;
mod exports;
mod files;
#[cfg(test)]
mod fuzz_tests;
mod grab;
mod groups;
mod history;
mod imports;
mod infer;
mod input;
mod inspector;
mod marks;
mod materials;
mod nav;
mod notes;
mod organise;
mod pages;
mod recovery;
#[cfg(test)]
mod section_tests;
mod sections;
mod selection;
mod sheets;
mod shortcuts;
mod sketchup;
mod snap;
#[cfg(test)]
mod tests;
mod tools;
mod ui;
#[cfg(test)]
mod speed;
#[cfg(test)]
mod view_tests;
mod viewport;
mod views;
mod visibility;

use crate::camera::Camera;
use crate::doc::{Clip, Doc};
use crate::gl::Renderer;
use crate::look::{Look, Style};
use crate::material::{Paint, Uv};
use crate::render::{Item, Scene};
use crate::settings::{SIDE_WIDTH, Settings, data_dir};
use crate::units::Units;
use eframe::egui::{self, Color32, Modifiers, Pos2, Rect, vec2};
use eframe::glow;
use files::Pending;
use glam::DVec3;
use std::cell::{OnceCell, RefCell};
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
    /// What the newest undo step goes on with.
    ongoing: Option<history::Ongoing>,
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
    /// What to paint with; `None` removes paint.
    color: Option<Paint>,
    /// The face whose picture painting continues, and where that lies.
    source: Option<(u32, Uv)>,
    materials: materials::Editor,

    /// In the world, whichever group is being edited.
    camera: Camera,
    /// World point the view turns around.
    pivot: DVec3,
    nav: nav::Nav,
    look: Look,
    tabs: pages::Tabs,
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
    exports: exports::Exports,
    imports: imports::Imports,
    recovery: recovery::Recovery,
    naming: Option<sections::Naming>,
    inspector: Option<inspector::Inspector>,
    quitting: bool,
    /// Message shown instead of the tool's hint.
    note: String,
    title: String,
    turkish: bool,
    unit: Units,
    grid: bool,
    axes: bool,
    /// Show hidden and soft geometry, so that it can be picked.
    show_hidden: bool,
    hide_guides: bool,
    /// Shows everything in the colour of its tag.
    color_by_tag: bool,
    /// Text being edited in the view.
    writing: Option<notes::Writing>,
    order: organise::Order,
    /// A factor to scale everything by, waiting for confirmation.
    rescale: Option<f64>,
    /// The dialog about units is open.
    units_open: bool,
    lettering: ui::letters::Lettering,
    sights: notes::Sights,
    /// For measuring text outside of drawing; absent in tests.
    fonts: Option<egui::Context>,
    help: bool,
    /// The style for new documents, window and panels. `remember` adds language, unit, grid and axes.
    /// The last measurement shown by a tool.
    reading: RefCell<String>,
    /// What is outside the group being edited is left out.
    hide_rest: bool,
    settings: Settings,
    keymap: shortcuts::Keymap,
    /// The dialog about it.
    keys_open: Option<ui::keys::Chooser>,
    /// As they are on disk.
    saved: Settings,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>, settings: Settings) -> Result<Self, String> {
        let gl = cc.gl.as_ref().ok_or("OpenGL is not available")?;
        cc.egui_ctx.set_theme(egui::Theme::Light);
        let mut app = Self::with_renderer(Some(Arc::new(Mutex::new(Renderer::new(gl)?))), settings);
        if let Some(dir) = data_dir() {
            app.recovery = recovery::Recovery::new(&dir.join("recovery"));
        }
        app.fonts = Some(cc.egui_ctx.clone());
        if let Some(p) = path {
            app.load(p);
        }
        Ok(app)
    }

    fn with_renderer(renderer: Option<Arc<Mutex<Renderer>>>, settings: Settings) -> Self {
        let mut app = Self {
            doc: Doc::default(),
            undo: vec![],
            redo: vec![],
            retypable: false,
            ongoing: None,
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
            color: Some(ui::panels::materials::DEFAULT.into()),
            source: None,
            materials: materials::Editor::default(),
            camera: Camera::default(),
            pivot: DVec3::ZERO,
            nav: nav::Nav::default(),
            look: Look { style: settings.style, ..Look::default() },
            tabs: pages::Tabs::default(),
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
            imports: imports::Imports::default(),
            recovery: recovery::Recovery::default(),
            exports: exports::Exports::default(),
            naming: None,
            inspector: None,
            quitting: false,
            note: String::new(),
            title: String::new(),
            turkish: settings.turkish,
            unit: Units { comma: settings.turkish, ..settings.unit },
            grid: settings.grid,
            axes: settings.axes,
            show_hidden: false,
            hide_guides: false,
            color_by_tag: false,
            writing: None,
            order: organise::Order::default(),
            rescale: None,
            units_open: false,
            lettering: Default::default(),
            sights: notes::Sights::default(),
            fonts: None,
            help: false,
            saved: settings.clone(),
            keymap: shortcuts::Keymap::new(&settings.keys),
            keys_open: None,
            reading: RefCell::default(),
            hide_rest: false,
            settings,
        };
        app.set_tool(&rect::INFO);
        app
    }

    /// Picks the text for the chosen language.
    fn t(&self, tr: &'static str, en: &'static str) -> &'static str {
        if self.turkish { tr } else { en }
    }
    /// A change of style by the user, which new documents will start with.
    fn restyle(&mut self, f: impl FnOnce(&mut Style)) {
        f(&mut self.look.style);
        self.settings.style = self.look.style;
    }
    /// Writes the settings when one was changed, and at the end those that change all the time too.
    fn remember(&mut self, ctx: &egui::Context, end: bool) {
        let s = &mut self.settings;
        ctx.input(|i| {
            let v = i.viewport();
            s.maximized = v.maximized.unwrap_or(false);
            if let (Some(r), false) = (v.inner_rect, s.maximized) {
                s.window = [r.width(), r.height()];
            }
        });
        (s.turkish, s.grid, s.axes) = (self.turkish, self.grid, self.axes);
        let old = &self.saved;
        let calm = Settings { window: old.window, maximized: old.maximized, side_width: old.side_width, ..s.clone() };
        // Not at every step of a slider.
        if (calm != *old && !ctx.input(|i| i.pointer.any_down())) || (end && s != old) {
            s.save();
            self.saved = s.clone();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.unit.comma = self.turkish;
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        let columns = ui::toolbar::columns(ui.available_height());
        egui::Panel::left("tools").resizable(false).exact_size(ui::toolbar::width(columns)).show(ui, |ui| self.toolbar(ui, columns));
        let side = egui::Panel::right("side").resizable(true).default_size(self.settings.side_width);
        let side = side.size_range(SIDE_WIDTH).show(ui, |ui| self.side(ui));
        self.settings.side_width = side.response.rect.width();
        if !self.doc.pages.is_empty() {
            egui::Panel::top("scenes").show(ui, |ui| self.page_tabs(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.viewport(ui));
        self.dropped(&ctx);
        self.dialogs(&ctx);
        self.autosave(&ctx);

        let opened = self.imports.opened.as_ref().and_then(|p| p.file_stem());
        let name = self.path.as_ref().and_then(|p| p.file_name()).or(opened).map(|n| n.to_string_lossy().into_owned());
        let title = format!("{}{} — sketch-down", if self.dirty { "● " } else { "" }, name.as_deref().unwrap_or(self.t("Adsız", "Untitled")));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        self.remember(&ctx, ctx.input(|i| i.viewport().close_requested()));
    }
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        // Ended from outside with work unsaved, the copy is worth keeping.
        if !self.dirty || self.quitting {
            self.recovery.close();
        }
        if let (Some(gl), Some(r)) = (gl, &self.renderer)
            && let Ok(mut r) = r.lock()
        {
            r.destroy(gl);
        }
    }
}
