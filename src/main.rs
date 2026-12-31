#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod camera;
mod doc;
mod export;
mod fold;
mod frame;
mod geom;
mod icons;
mod model;
mod offset;
mod render;
mod units;

fn run(path: Option<std::path::PathBuf>, multisampling: u16) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("sketch-down")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([720.0, 480.0]),
        renderer: eframe::Renderer::Glow,
        multisampling,
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native("sketch-down", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, path)?))))
}

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    match run(path.clone(), 4) {
        // Virtual machines and old drivers may offer no multisampled surface.
        Err(eframe::Error::NoGlutinConfigs(..)) => run(path, 0),
        r => r,
    }
}
