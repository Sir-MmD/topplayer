//! VR projection and stereoscopic 3D output.
//!
//! The player renders a decoded frame into a texture. [`Renderer`] then draws that texture to
//! the screen, unwrapping the VR projection and combining the two eyes for the chosen display.

mod anaglyph;
mod detect;
mod render;

pub use anaglyph::{AnaglyphColors, AnaglyphStyle, matrices};
pub use detect::{Detected, Tags, from_name};
pub use render::{EyeView, Renderer};

/// How the picture is wrapped around the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Projection {
    #[default]
    Flat,
    Equirect360,
    Equirect180,
    /// One circular lens image per eye, with the lens angle in degrees.
    Fisheye { lens: f32 },
    /// 3x2 cube faces: right, left, up / down, front, back.
    Cubemap,
    /// Equi-angular cubemap: left, front, right / down, back, up (bottom row turned).
    Eac,
}

impl Projection {
    pub fn is_vr(self) -> bool {
        self != Self::Flat
    }
    fn code(self) -> i32 {
        match self {
            Self::Flat => 0,
            Self::Equirect360 => 1,
            Self::Equirect180 => 2,
            Self::Fisheye { .. } => 3,
            Self::Cubemap => 4,
            Self::Eac => 5,
        }
    }
}

/// How the two eyes are packed into the source frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Mono,
    SideBySide,
    TopBottom,
}

/// What the display needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Output {
    #[default]
    LeftOnly,
    RightOnly,
    SideBySide,
    TopBottom,
    RowInterleaved,
    ColumnInterleaved,
    Checkerboard,
    Anaglyph(AnaglyphColors, AnaglyphStyle),
    /// Alternate eyes on successive refreshes, for shutter glasses.
    FrameSequential,
}

impl Output {
    fn code(self) -> i32 {
        match self {
            Self::LeftOnly => 0,
            Self::RightOnly => 1,
            Self::SideBySide => 2,
            Self::TopBottom => 3,
            Self::RowInterleaved => 4,
            Self::ColumnInterleaved => 5,
            Self::Checkerboard => 6,
            Self::Anaglyph(..) => 7,
            Self::FrameSequential => 8,
        }
    }
}

/// How the VR view is drawn on a flat screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lens {
    #[default]
    Normal,
    /// Wide stereographic view; looking down gives a "little planet".
    LittlePlanet,
    /// Front, left, right and rear cameras in a 2x2 grid, 90 degrees each.
    FourCameras,
}

/// Viewing direction in degrees. Positive yaw looks right, positive pitch looks up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// Horizontal field of view.
    pub fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 90.0 }
    }
}

impl Camera {
    pub const FOV: std::ops::RangeInclusive<f32> = 30.0..=150.0;

    /// Turn by a mouse drag, keeping the picture under the cursor.
    pub fn drag(&mut self, dx: f32, dy: f32, view_width: f32) {
        let per_px = self.fov / view_width.max(1.0);
        self.turn(-dx * per_px, dy * per_px);
    }

    pub fn turn(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw + 180.0).rem_euclid(360.0) - 180.0;
        self.pitch = (self.pitch + pitch).clamp(-90.0, 90.0);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.fov = (self.fov * factor).clamp(*Self::FOV.start(), *Self::FOV.end());
    }

    /// Column-major rotation from view space (x right, y up, -z forward) to the world.
    fn matrix(&self) -> [f32; 9] {
        let (sy, cy) = (-self.yaw.to_radians()).sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        let (sr, cr) = (-self.roll.to_radians()).sin_cos();
        [
            cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr,
            -cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr,
            sy * cp, -sp, cy * cp,
        ]
    }
}

/// Everything the renderer needs to draw one frame.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Settings {
    pub projection: Projection,
    pub layout: Layout,
    pub output: Output,
    pub lens: Lens,
    pub camera: Camera,
    /// The source stores the right eye first.
    pub swap_eyes: bool,
    /// Mirror each eye left to right.
    pub mirror: bool,
    /// Show the 180 degree picture around the back too, instead of black.
    pub wrap_180: bool,
    /// Offset of the right eye, as a fraction of the picture, to tune depth.
    pub right_shift: [f32; 2],
}

impl Settings {
    /// False when the frame can go to the screen untouched.
    pub fn is_active(&self) -> bool {
        self.projection.is_vr() || self.layout != Layout::Mono || self.mirror
    }

    /// Change the view. A little planet needs to be seen from straight above, at the widest angle.
    pub fn set_lens(&mut self, lens: Lens) {
        let camera = Camera { yaw: self.camera.yaw, ..Camera::default() };
        if lens == Lens::LittlePlanet {
            self.camera = Camera { pitch: -90.0, fov: *Camera::FOV.end(), ..camera };
        } else if self.lens == Lens::LittlePlanet {
            self.camera = camera;
        }
        self.lens = lens;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forward(c: Camera) -> [f32; 3] {
        let m = c.matrix();
        [-m[6], -m[7], -m[8]]
    }

    #[test]
    fn camera_axes() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(near(forward(Camera::default()), [0.0, 0.0, -1.0]));
        assert!(near(forward(Camera { yaw: 90.0, ..Default::default() }), [1.0, 0.0, 0.0]));
        assert!(near(forward(Camera { pitch: 90.0, ..Default::default() }), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn little_planet_looks_down_and_back_up() {
        let mut s = Settings { camera: Camera { yaw: 30.0, fov: 70.0, ..Default::default() }, ..Default::default() };
        s.set_lens(Lens::FourCameras);
        assert_eq!(s.camera.fov, 70.0);
        s.set_lens(Lens::LittlePlanet);
        assert_eq!((s.camera.yaw, s.camera.pitch, s.camera.fov), (30.0, -90.0, 150.0));
        s.set_lens(Lens::Normal);
        assert_eq!((s.camera.yaw, s.camera.pitch, s.camera.fov), (30.0, 0.0, 90.0));
    }

    #[test]
    fn camera_limits() {
        let mut c = Camera::default();
        c.turn(270.0, 200.0);
        assert_eq!((c.yaw, c.pitch), (-90.0, 90.0));
        c.zoom(100.0);
        assert_eq!(c.fov, 150.0);
    }
}
