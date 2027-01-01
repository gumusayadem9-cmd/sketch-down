//! Windows release packages contain a private copy of Mesa. Never change the
//! system driver. A new process is needed after WGL has loaded opengl32.dll.
use std::{env, fs, io, path::Path, process::Command};
use flate2::read::GzDecoder;

const CHILD: &str = "SKETCHDOWN_MESA_CHILD";

fn software(dir: &Path) -> io::Result<()> {
    let app = dir.join("SketchDown.exe");
    fs::copy(env::current_exe()?, &app)?;
    for (name, bytes) in [
        ("opengl32.dll", &include_bytes!(concat!(env!("MESA_BUNDLE"), "/opengl32.dll.gz"))[..]),
        ("libgallium_wgl.dll", &include_bytes!(concat!(env!("MESA_BUNDLE"), "/libgallium_wgl.dll.gz"))[..]),
    ] {
        let mut file = fs::File::create_new(dir.join(name))?;
        io::copy(&mut GzDecoder::new(bytes), &mut file)?;
        file.sync_all()?;
    }
    let status = Command::new(app)
        .args(env::args_os().skip(1))
        .env(CHILD, "1")
        .env("GALLIUM_DRIVER", "llvmpipe")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .env("LP_NUM_THREADS", "2")
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!("Mesa: {status}")));
    }
    Ok(())
}

fn fallback() -> io::Result<()> {
    // Use a unique directory per run so two instances cannot replace each
    // other's loaded libraries. Never execute previously extracted files.
    let root = crate::settings::data_dir().ok_or_else(|| io::Error::other("LOCALAPPDATA"))?;
    fs::create_dir_all(&root)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = root.join(format!("mesa-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = software(&dir);
    let _ = fs::remove_dir_all(dir);
    result
}

pub fn launch() -> eframe::Result {
    if env::var_os(CHILD).is_some() {
        return crate::desktop();
    }
    let reason = if env::var("SKETCHDOWN_GRAPHICS").as_deref() == Ok("software") {
        String::from("Mesa")
    } else {
        match crate::desktop() {
            Err(e @ (eframe::Error::Glutin(_) | eframe::Error::OpenGL(_)
                | eframe::Error::NoGlutinConfigs(..) | eframe::Error::AppCreation(_))) => e.to_string(),
            other => return other,
        }
    };
    if let Err(err) = fallback() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("SketchDown")
            .set_description(format!("Grafik başlatılamadı / Graphics startup failed\n{reason}\n{err}"))
            .show();
        return Err(eframe::Error::AppCreation(Box::new(err)));
    }
    Ok(())
}
