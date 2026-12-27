//! Color themes.

use slint::Color;

pub struct Theme {
    pub ground: u32, pub panel: u32, pub raised: u32, pub line: u32, pub hover: u32, pub ink: u32, pub soft: u32, pub knob: u32,
    /// Backgrounds of chosen rows, and the text on them.
    pub chosen: u32, pub on_chosen: u32,
    /// Whatever is switched on.
    pub active: u32,
}

/// The first one is the default. Its colors are those of the logo.
pub const THEMES: &[(&str, Theme)] = &[
    ("topplayer", Theme { ground: 0x17151f, panel: 0x1f1d29, raised: 0x282535, line: 0x47435a, hover: 0x343044, ink: 0xf7f6fb, soft: 0xb4b0c4, knob: 0x85819a, chosen: 0xffffff, on_chosen: 0x17151f, active: 0x00c8e8 }),
    ("graphite", Theme { ground: 0x211f1f, panel: 0x2a2727, raised: 0x322e2e, line: 0x4a4442, hover: 0x3b3635, ink: 0xf1ebe4, soft: 0xb9aea4, knob: 0x8a7f78, chosen: 0xf3d9b8, on_chosen: 0x211f1f, active: 0xf3d9b8 }),
    ("midnight", Theme { ground: 0x10151d, panel: 0x171e29, raised: 0x1e2734, line: 0x35435a, hover: 0x263242, ink: 0xe8edf4, soft: 0xa3afc0, knob: 0x6f7f95, chosen: 0xc3d8f2, on_chosen: 0x10151d, active: 0xc3d8f2 }),
    ("black", Theme { ground: 0x000000, panel: 0x0b0b0b, raised: 0x161616, line: 0x383838, hover: 0x242424, ink: 0xf4f4f4, soft: 0xacacac, knob: 0x7c7c7c, chosen: 0xe6e0d8, on_chosen: 0x000000, active: 0xe6e0d8 }),
    ("paper", Theme { ground: 0xf7f3ec, panel: 0xece6dc, raised: 0xfffdf9, line: 0xc6bcae, hover: 0xddd5c8, ink: 0x2a2622, soft: 0x6a6158, knob: 0x8f8478, chosen: 0x4b423a, on_chosen: 0xfdf9f2, active: 0x4b423a }),
    ("contrast", Theme { ground: 0x000000, panel: 0x000000, raised: 0x000000, line: 0xffffff, hover: 0x3a3a00, ink: 0xffffff, soft: 0xffffff, knob: 0xffffff, chosen: 0xffee00, on_chosen: 0x000000, active: 0x0080a0 }),
];

pub const ACCENTS: &[(&str, u32)] = &[("red", 0xff2f4b), ("coral", 0xf0644a), ("sea", 0x35a7c4), ("moss", 0x79a83f), ("gold", 0xe0a526), ("violet", 0xa07be0)];

pub fn rgb(v: u32) -> Color {
    Color::from_argb_encoded(0xff00_0000 | v)
}

/// Paint every window: `Look` is separate in each.
#[macro_export]
macro_rules! paint {
    ($theme:expr, $accent:expr, $($window:expr),+) => {{
        let t: &$crate::look::Theme = $theme;
        $(
            let l = $window.global::<$crate::Look>();
            l.set_ground($crate::look::rgb(t.ground));
            l.set_panel($crate::look::rgb(t.panel));
            l.set_raised($crate::look::rgb(t.raised));
            l.set_line($crate::look::rgb(t.line));
            l.set_hover($crate::look::rgb(t.hover));
            l.set_ink($crate::look::rgb(t.ink));
            l.set_soft($crate::look::rgb(t.soft));
            l.set_knob($crate::look::rgb(t.knob));
            l.set_chosen($crate::look::rgb(t.chosen));
            l.set_on_chosen($crate::look::rgb(t.on_chosen));
            l.set_active($crate::look::rgb(t.active));
            l.set_accent($crate::look::rgb($accent));
        )+
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(v: u32) -> f32 {
        let c = |s: u32| { let x = ((v >> s) & 255) as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
        0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
    }
    fn contrast(a: u32, b: u32) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable() {
        for (name, t) in THEMES {
            for back in [t.ground, t.panel, t.raised, t.hover] {
                assert!(contrast(t.ink, back) >= 7.0, "{name} ink {:.1}", contrast(t.ink, back));
            }
            for back in [t.ground, t.panel, t.raised] {
                assert!(contrast(t.soft, back) >= 4.5, "{name} soft {:.1}", contrast(t.soft, back));
            }
            assert!(contrast(t.on_chosen, t.chosen) >= 7.0, "{name} chosen row");
            for back in [t.ground, t.panel, t.line] {
                assert!(contrast(t.active, back) >= 3.0, "{name} active {:.1}", contrast(t.active, back));
            }
        }
        for (name, a) in ACCENTS {
            assert!(contrast(0x17151f, *a) >= 4.5, "{name} {:.1}", contrast(0x17151f, *a));
        }
    }
}
