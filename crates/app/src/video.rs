//! Draws mpv's frames under the interface, through the VR engine.

use crate::hdr::{Layer, Place, Range};
use glow::HasContext;
use std::ffi::CStr;
use topplayer_core::{Player, Video};
use topplayer_vr::{Layout, Output, Renderer, Settings};
use topplayer_xr::{Event, Headset, Window, Words};

pub struct Screen {
    gl: glow::Context,
    renderer: Renderer,
    video: Video,
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
    /// The texture has 10 bits per color.
    deep: bool,
    odd: bool,
    window: Option<Window>,
    /// Made for the first HDR film. An error stays, so that it is only tried once.
    layer: Option<Result<Layer, String>>,
    goggles: Option<Goggles>,
}

/// The headset and the last few frames that were handed to it. It may still draw an older one
/// while the next is being made.
struct Goggles {
    headset: Headset,
    ring: [glow::Texture; 4],
    now: usize,
    size: (i32, i32),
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
    /// Send the picture to the screen as HDR, no brighter than this many nits.
    pub hdr: Option<Hdr>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hdr {
    pub peak: u32,
    /// The window in pixels and in the desktop's own units.
    pub window: (i32, i32),
    pub points: (i32, i32),
}

impl Screen {
    /// # Safety
    /// Slint's OpenGL context must be current here, in every later call, and on drop.
    pub unsafe fn new(player: &Player, loader: &dyn Fn(&CStr) -> *const std::ffi::c_void, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|s| loader(s));
            println!("OpenGL: {} on {}", gl.get_parameter_string(glow::VERSION), gl.get_parameter_string(glow::RENDERER));
            let renderer = Renderer::new(&gl)?;
            let video = Video::new(player, loader, chip(), on_frame).map_err(|e| e.to_string())?;
            let (fbo, texture) = (gl.create_framebuffer()?, gl.create_texture()?);
            Ok(Self { gl, renderer, video, fbo, texture, size: (0, 0), deep: false, odd: false, window: Window::current(), layer: None, goggles: None })
        }
    }

    fn resize(&mut self, size: (i32, i32), deep: bool) {
        if (self.size, self.deep) == (size, deep) {
            return;
        }
        (self.size, self.deep) = (size, deep);
        self.allocate(self.texture, size, deep);
        unsafe { self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texture), 0) };
    }

    fn allocate(&self, texture: glow::Texture, size: (i32, i32), deep: bool) {
        let gl = &self.gl;
        let (inner, kind) = if deep { (glow::RGB10_A2, glow::UNSIGNED_INT_2_10_10_10_REV) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, size.0, size.1, 0, glow::RGBA, kind, glow::PixelUnpackData::Slice(None));
            for (key, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
            }
        }
    }

    pub fn has_headset(&self) -> bool {
        self.goggles.is_some()
    }

    pub fn start_headset(&mut self, tell: impl Fn(Event) + Send + 'static) -> Result<(), String> {
        let window = self.window.as_ref().ok_or("The headset needs a window that draws through EGL")?;
        let made = window.run(|| {
            let mut ring = [self.texture; 4];
            for t in &mut ring {
                *t = unsafe { self.gl.create_texture() }?;
            }
            Ok::<_, String>(Goggles { headset: Headset::start(window, tell)?, ring, now: 0, size: (0, 0) })
        });
        self.goggles = Some(made.ok_or("The window's graphics connection is gone")??);
        Ok(())
    }

    pub fn headset(&self) -> Option<&Headset> {
        self.goggles.as_ref().map(|g| &g.headset)
    }

    /// Forget a headset that has ended.
    pub fn end_headset(&mut self) {
        let Some(g) = self.goggles.take() else { return };
        let clean = || unsafe {
            g.headset.clean(&self.gl);
            drop(g.headset);
            g.ring.into_iter().for_each(|t| self.gl.delete_texture(t));
        };
        if let Some(w) = &self.window {
            w.run(clean);
        }
    }

    /// Draw the current video frame for the headset, whether or not the window is visible.
    pub fn feed(&mut self, f: &Frame, screen: f32) {
        let (Some(mut g), Some(window)) = (self.goggles.take(), self.window.take()) else { return };
        let active = f.settings.is_active();
        // Without 3D, mpv draws the picture in its final shape.
        let size = if active { f.source } else { (f.source.0, (f.source.0 as f32 / f.eye_aspect.max(0.01)).round() as i32) };
        if size.0 > 1 && size.1 > 1 {
            window.run(|| unsafe {
                let gl = &self.gl;
                let before = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
                let limit = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
                let size = (size.0.min(limit), size.1.min(limit));
                if g.size != size {
                    g.size = size;
                    g.ring.iter().for_each(|t| self.allocate(*t, size, false));
                }
                g.now = (g.now + 1) % g.ring.len();
                let texture = g.ring[g.now];
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
                // The window's own picture must be attached again later.
                self.size = (0, 0);
                if let Err(e) = self.video.render(self.fbo.0.get() as i32, size.0, size.1, false) {
                    eprintln!("video: {e}");
                }
                gl.bind_framebuffer(glow::FRAMEBUFFER, before);
                let settings = if active { f.settings } else { Settings::default() };
                g.headset.show(gl, texture, size, settings, f.eye_aspect, screen);
            });
        }
        (self.goggles, self.window) = (Some(g), Some(window));
    }

    /// What the screen under the window can show. The first call sets up the layer for HDR.
    ///
    /// # Safety
    /// The window's GL context must be current, and `place` must belong to that window.
    pub unsafe fn hdr_screen(&mut self, place: impl FnOnce() -> Option<Place>) -> Option<Range> {
        if self.layer.is_none() {
            let made = place().ok_or_else(|| crate::hdr::DESKTOP.to_string()).and_then(|p| unsafe { Layer::new(&self.gl, p) });
            if let Err(e) = &made {
                eprintln!("HDR: {e}");
            }
            self.layer = Some(made);
        }
        self.range()
    }

    /// Why there is no HDR.
    pub fn no_hdr(&self) -> Option<&str> {
        self.layer.as_ref()?.as_ref().err().map(String::as_str)
    }

    /// What the screen can show, without setting anything up.
    pub fn range(&mut self) -> Option<Range> {
        self.layer.as_mut()?.as_mut().ok().map(Layer::screen)
    }

    pub fn draw(&mut self, f: &Frame) {
        let [x, y, w, h] = f.area.map(|v| v.round() as i32);
        if w < 2 || h < 2 {
            return;
        }
        unsafe {
            let before = self.gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let active = f.settings.is_active() && f.source.0 > 0;
            // The headset gets whole frames, and the window shows the same ones.
            let shared = self.goggles.as_ref().filter(|g| g.size.0 > 0).map(|g| g.ring[g.now]);
            if shared.is_none() {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                let limit = self.gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
                self.resize(if active { (f.source.0.min(limit), f.source.1.min(limit)) } else { (w, h) }, f.hdr.is_some());
                if let Err(e) = self.video.render(self.fbo.0.get() as i32, self.size.0, self.size.1, self.deep) {
                    eprintln!("video: {e}");
                }
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, before);
            }

            let bottom = f.window_height - y - h;
            let mut view = [x, bottom, w, h];
            if (active && !f.settings.projection.is_vr()) || (!active && shared.is_some()) {
                view = fit(view, f.eye_aspect);
            }
            let settings = if active { f.settings } else { Settings::default() };
            self.odd = !self.odd;
            let mut below = false;
            if let Some(Ok(layer)) = &mut self.layer {
                match f.hdr {
                    Some(hdr) => match layer.draw(&self.gl, hdr.window, hdr.points, hdr.peak, |r| r.draw(&self.gl, self.texture, view, &settings, self.odd)) {
                        Ok(()) => below = true,
                        Err(e) => {
                            eprintln!("HDR: {e}");
                            self.layer = Some(Err(e));
                        }
                    },
                    None => layer.hide(),
                }
            }

            // Black behind the picture, or a hole that shows the layer below.
            self.gl.enable(glow::SCISSOR_TEST);
            self.gl.scissor(x, bottom, w, h);
            self.gl.clear_color(0.0, 0.0, 0.0, if below { 0.0 } else { 1.0 });
            self.gl.clear(glow::COLOR_BUFFER_BIT);
            self.gl.disable(glow::SCISSOR_TEST);
            if !below {
                self.renderer.draw(&self.gl, shared.unwrap_or(self.texture), view, &settings, self.odd);
            }
        }
    }

    /// No video is shown now.
    pub fn no_video(&mut self) {
        if let Some(Ok(layer)) = &mut self.layer {
            layer.hide();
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

/// Only Linux needs to be told which chip draws.
#[cfg(not(target_os = "linux"))]
fn chip() -> Option<std::fs::File> {
    None
}

/// The device file of the graphics chip behind the current GL context.
#[cfg(target_os = "linux")]
fn chip() -> Option<std::fs::File> {
    use khronos_egl as egl;
    use std::ffi::{CStr, c_char, c_void};
    const DEVICE: egl::Int = 0x322C;
    const RENDER_NODE: egl::Int = 0x3377;
    let egl = unsafe { egl::DynamicInstance::<egl::EGL1_4>::load_required() }.ok()?;
    let display = egl.get_current_display()?;
    let path = unsafe {
        let query: extern "system" fn(*mut c_void, egl::Int, *mut isize) -> egl::Boolean = std::mem::transmute(egl.get_proc_address("eglQueryDisplayAttribEXT")?);
        let describe: extern "system" fn(*mut c_void, egl::Int) -> *const c_char = std::mem::transmute(egl.get_proc_address("eglQueryDeviceStringEXT")?);
        let mut device = 0;
        if query(display.as_ptr(), DEVICE, &raw mut device) == 0 {
            return None;
        }
        let name = describe(device as *mut c_void, RENDER_NODE);
        (!name.is_null()).then(|| CStr::from_ptr(name).to_string_lossy().into_owned())?
    };
    std::fs::OpenOptions::new().read(true).write(true).open(path).ok()
}

/// Subtitles as a picture for the headset.
pub fn words(text: &str) -> Option<Words> {
    const LINE: usize = 42;
    let mut lines: Vec<String> = Vec::new();
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() >= LINE {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines.retain(|l| !l.is_empty());
    if lines.is_empty() {
        return None;
    }
    let height = 80 * lines.len() + 30;
    let rows: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("<text x=\"800\" y=\"{}\">{}</text>", 70 + 80 * i, l.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")))
        .collect();
    // The outline lies under the letters, so it is a copy of its own.
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1600\" height=\"{height}\" font-family=\"Barlow\" font-weight=\"600\" font-size=\"66\" text-anchor=\"middle\"><g fill=\"black\" stroke=\"black\" stroke-width=\"9\" stroke-linejoin=\"round\">{rows}</g><g fill=\"white\">{rows}</g></svg>"
    );
    let image = slint::Image::load_from_svg_data(svg.as_bytes()).ok()?.to_rgba8_premultiplied()?;
    Some(Words { width: image.width(), height: image.height(), pixels: image.as_bytes().to_vec() })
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
