//! Draws mpv's frames under the interface, through the VR engine.

use glow::HasContext;
use std::ffi::CStr;
use topplayer_core::{Player, Video};
use topplayer_vr::{Layout, Output, Renderer, Settings};

pub struct Screen {
    gl: glow::Context,
    renderer: Renderer,
    video: Video,
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
    odd: bool,
}

/// One draw request, in window pixels with the origin at the top left.
pub struct Frame {
    pub area: [f32; 4],
    pub window_height: i32,
    /// Size of the decoded video, used at full size when VR or 3D is on.
    pub source: (i32, i32),
    pub settings: Settings,
    /// Shape of one eye's picture for flat 3D.
    pub eye_aspect: f32,
}

impl Screen {
    /// # Safety
    /// Slint's OpenGL context must be current here, in every later call, and on drop.
    pub unsafe fn new(player: &Player, loader: &dyn Fn(&CStr) -> *const std::ffi::c_void, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|s| loader(s));
            println!("OpenGL: {} on {}", gl.get_parameter_string(glow::VERSION), gl.get_parameter_string(glow::RENDERER));
            let renderer = Renderer::new(&gl)?;
            let video = Video::new(player, loader, on_frame).map_err(|e| e.to_string())?;
            let (fbo, texture) = (gl.create_framebuffer()?, gl.create_texture()?);
            Ok(Self { gl, renderer, video, fbo, texture, size: (0, 0), odd: false })
        }
    }

    fn resize(&mut self, size: (i32, i32)) {
        if self.size == size {
            return;
        }
        self.size = size;
        let gl = &self.gl;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size.0, size.1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            for (key, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
            }
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texture), 0);
        }
    }

    pub fn draw(&mut self, f: &Frame) {
        let [x, y, w, h] = f.area.map(|v| v.round() as i32);
        if w < 2 || h < 2 {
            return;
        }
        unsafe {
            let before = self.gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            let active = f.settings.is_active() && f.source.0 > 0;
            let limit = self.gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
            self.resize(if active { (f.source.0.min(limit), f.source.1.min(limit)) } else { (w, h) });
            if let Err(e) = self.video.render(self.fbo.0.get() as i32, self.size.0, self.size.1) {
                eprintln!("video: {e}");
            }
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, before);

            // Black behind the picture, then the picture itself.
            let bottom = f.window_height - y - h;
            self.gl.enable(glow::SCISSOR_TEST);
            self.gl.scissor(x, bottom, w, h);
            self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
            self.gl.disable(glow::SCISSOR_TEST);
            let mut view = [x, bottom, w, h];
            if active && !f.settings.projection.is_vr() {
                view = fit(view, f.eye_aspect);
            }
            let settings = if active { f.settings } else { Settings::default() };
            self.odd = !self.odd;
            self.renderer.draw(&self.gl, self.texture, view, &settings, self.odd);
        }
    }

    /// Make everything drawn so far see-through, in a window whose surface has transparency.
    pub fn fade(&self, opacity: f32) {
        let gl = &self.gl;
        unsafe {
            let mut size = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut size);
            gl.enable(glow::BLEND);
            // Keep what is there, times the constant: the surface holds colors already scaled by alpha.
            gl.blend_func(glow::ZERO, glow::CONSTANT_ALPHA);
            gl.blend_color(0.0, 0.0, 0.0, opacity);
            self.renderer.fill(gl);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.viewport(size[0], size[1], size[2], size[3]);
        }
    }

    pub fn swapped(&self) {
        self.video.swapped();
    }

    /// The whole window as RGB, top row first.
    pub fn grab(&self, w: i32, h: i32) -> Vec<u8> {
        let mut rgba = vec![0; (w * h * 4) as usize];
        unsafe {
            self.gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
        }
        rgba.chunks((w * 4) as usize).rev().flat_map(|row| row.chunks(4).flat_map(|p| [p[0], p[1], p[2]])).collect()
    }
}

fn fit([x, y, w, h]: [i32; 4], aspect: f32) -> [i32; 4] {
    let (fw, fh) = (w as f32, h as f32);
    let (nw, nh) = if fw / fh > aspect { ((fh * aspect).round() as i32, h) } else { (w, (fw / aspect).round() as i32) };
    [x + (w - nw) / 2, y + (h - nh) / 2, nw, nh]
}

/// Shape of one eye. Half-width and half-height packing is assumed unless the frame is too
/// wide or too tall for that, or `full` says each eye has its full size.
pub fn eye_aspect(video_aspect: f32, layout: Layout, full: Option<bool>) -> f32 {
    match layout {
        Layout::Mono => video_aspect,
        Layout::SideBySide if full.unwrap_or(video_aspect > 2.8) => video_aspect / 2.0,
        Layout::TopBottom if full.unwrap_or(video_aspect < 1.2) => video_aspect * 2.0,
        _ => video_aspect,
    }
}

/// How the interface should place subtitles: 0 leaves them to mpv.
pub fn subtitle_mode(s: &Settings) -> i32 {
    match s.output {
        _ if !s.is_active() => 0,
        Output::SideBySide => 2,
        Output::TopBottom => 3,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert_eq!(eye_aspect(16.0 / 9.0, Layout::SideBySide, None), 16.0 / 9.0);
        assert_eq!(eye_aspect(32.0 / 9.0, Layout::SideBySide, None), 16.0 / 9.0);
        assert_eq!(eye_aspect(8.0 / 9.0, Layout::TopBottom, None), 16.0 / 9.0);
        assert_eq!(fit([0, 0, 1000, 1000], 2.0), [0, 250, 1000, 500]);
    }
}
