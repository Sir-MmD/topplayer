//! HDR pictures go out on Wayland only. This stands in elsewhere, where films are fitted to normal brightness.

use topplayer_vr::Renderer;

pub const DESKTOP: &str = "This desktop does not take HDR pictures";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub peak: f32,
    pub white: f32,
}

impl Range {
    pub fn is_hdr(self) -> bool {
        false
    }

    pub fn film_peak(self) -> f32 {
        203.0
    }
}

pub struct Place;

/// Never made.
pub enum Layer {}

impl Layer {
    pub unsafe fn new(_: &glow::Context, _: Place) -> Result<Self, String> {
        Err(DESKTOP.into())
    }

    pub fn screen(&mut self) -> Range {
        Range::default()
    }

    pub unsafe fn draw(&mut self, _: &glow::Context, _: (i32, i32), _: (i32, i32), _: u32, _: impl FnOnce(&Renderer)) -> Result<(), String> {
        match *self {}
    }

    pub fn hide(&mut self) {}
}
