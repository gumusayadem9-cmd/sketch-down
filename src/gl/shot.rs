//! Drawing into memory instead of the window, for pictures of any size.

use super::{Renderer, View};
use crate::render::Scene;
use eframe::glow::{self, HasContext};

/// The framebuffers of one picture: drawn into with several samples, read from with one.
#[derive(Default)]
struct Canvas {
    fbo: [Option<glow::Framebuffer>; 2],
    store: [Option<glow::Renderbuffer>; 3],
}

impl Canvas {
    /// # Safety
    /// The context must be current, as for everything in `gl`.
    unsafe fn prepare(&mut self, gl: &glow::Context, w: i32, h: i32) -> Result<(), String> {
        unsafe {
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(0, 8);
            for (i, samples) in [samples, 0].into_iter().enumerate() {
                let fbo = gl.create_framebuffer()?;
                self.fbo[i] = Some(fbo);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                for (k, format, at) in [
                    (0, glow::RGBA8, glow::COLOR_ATTACHMENT0),
                    (1, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
                ] {
                    if i + k > 1 {
                        continue;
                    }
                    let store = gl.create_renderbuffer()?;
                    self.store[i * 2 + k] = Some(store);
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(store));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, format, w, h);
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, at, glow::RENDERBUFFER, Some(store));
                }
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    return Err("the framebuffer is incomplete".into());
                }
            }
            Ok(())
        }
    }
    unsafe fn free(self, gl: &glow::Context) {
        unsafe {
            self.fbo.into_iter().flatten().for_each(|f| gl.delete_framebuffer(f));
            self.store.into_iter().flatten().for_each(|r| gl.delete_renderbuffer(r));
        }
    }
}

impl Renderer {
    /// Four bytes per pixel, the top row first. `back` is the framebuffer to return to.
    pub fn shoot(
        &mut self,
        gl: &glow::Context,
        scenes: [&Scene; 2],
        view: &View,
        scale: f32,
        back: Option<glow::Framebuffer>,
    ) -> Result<Vec<u8>, String> {
        // SAFETY: called from egui's paint callback, with the context current.
        unsafe {
            let mut dims = [0; 2];
            gl.get_parameter_i32_slice(glow::MAX_VIEWPORT_DIMS, &mut dims);
            let most = gl.get_parameter_i32(glow::MAX_RENDERBUFFER_SIZE).min(dims[0]).min(dims[1]);
            let [w, h] = view.size.map(|s| s as i32);
            if w < 1 || h < 1 || w > most || h > most {
                return Err(format!("> {most} px"));
            }
            while gl.get_error() != glow::NO_ERROR {}
            let mut canvas = Canvas::default();
            let mut res = canvas.prepare(gl, w, h);
            let mut px = vec![];
            if res.is_ok() {
                gl.bind_framebuffer(glow::FRAMEBUFFER, canvas.fbo[0]);
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, w, h);
                gl.color_mask(true, true, true, true);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                self.paint(gl, scenes, view, scale, canvas.fbo[0], [0, 0, w, h]);
                gl.disable(glow::SCISSOR_TEST);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, canvas.fbo[0]);
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, canvas.fbo[1]);
                gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
                gl.bind_framebuffer(glow::FRAMEBUFFER, canvas.fbo[1]);
                px = vec![0u8; w as usize * h as usize * 4];
                gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
                gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
                // A driver may run out of memory only now.
                if gl.get_error() != glow::NO_ERROR {
                    res = Err("out of graphics memory".into());
                }
            }
            canvas.free(gl);
            gl.bind_framebuffer(glow::FRAMEBUFFER, back);
            gl.enable(glow::SCISSOR_TEST);
            res.map(|()| upright(&px, w as usize))
        }
    }
}

/// Turns the rows over and undoes the multiplication by the opacity.
fn upright(px: &[u8], w: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len());
    for row in px.chunks_exact(w * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            let a = p[3] as u32;
            let c = |x: u8| if a == 0 { 0 } else { ((x as u32 * 255 + a / 2) / a).min(255) as u8 };
            out.extend([c(p[0]), c(p[1]), c(p[2]), p[3]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_are_turned_over_and_clear_pixels_keep_their_colour() {
        let px = [10, 20, 30, 255, 0, 0, 0, 0, 50, 0, 0, 100, 200, 200, 200, 200];
        assert_eq!(super::upright(&px, 2), [128, 0, 0, 100, 255, 255, 255, 200, 10, 20, 30, 255, 0, 0, 0, 0]);
    }
}
