#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(all(windows, feature = "bundled-mesa"))]
mod windows_graphics;
mod app;
mod camera;
mod doc;
mod export;
mod fold;
mod fonts;
mod frame;
mod geom;
mod gl;
mod icons;
mod import;
mod look;
mod material;
mod model;
mod note;
mod offset;
mod page;
mod quick;
mod render;
mod section;
mod settings;
mod sun;
mod tags;
mod units;

use settings::Settings;

fn run(path: Option<std::path::PathBuf>, settings: Settings, multisampling: u16) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("sketch-down")
            .with_inner_size(settings.window)
            .with_maximized(settings.maximized)
            .with_min_inner_size([720.0, 480.0]),
        renderer: eframe::Renderer::Glow,
        multisampling,
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native("sketch-down", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, path, settings)?))))
}

/// Limits the memory of the process that reads SketchUp files; otherwise the system's own.
#[global_allocator]
static ALLOCATOR: import::skp::worker::Bounded = import::skp::worker::Bounded;

fn main() -> eframe::Result {
    if import::skp::worker::serve(std::env::args_os().skip(1)) {
        return Ok(());
    }
    #[cfg(all(windows, feature = "bundled-mesa"))]
    return windows_graphics::launch();

    #[cfg(not(all(windows, feature = "bundled-mesa")))]
    desktop()
}

fn desktop() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let settings = Settings::load();
    match run(path.clone(), settings.clone(), 4) {
        // Virtual machines and old drivers may offer no multisampled surface.
        Err(eframe::Error::NoGlutinConfigs(..)) => run(path, settings, 0),
        r => r,
    }
}
