//! Color themes.

use slint::Color;

pub struct Theme {
    pub ground: u32, pub panel: u32, pub raised: u32, pub line: u32, pub hover: u32, pub ink: u32, pub soft: u32, pub knob: u32,
    /// Backgrounds of chosen rows, and the text on them.
    pub sail: u32, pub on_sail: u32,
}

pub const THEMES: &[(&str, Theme)] = &[
    ("graphite", Theme { ground: 0x211f1f, panel: 0x2a2727, raised: 0x322e2e, line: 0x4a4442, hover: 0x3b3635, ink: 0xf1ebe4, soft: 0xb9aea4, knob: 0x8a7f78, sail: 0xf3d9b8, on_sail: 0x211f1f }),
    ("midnight", Theme { ground: 0x10151d, panel: 0x171e29, raised: 0x1e2734, line: 0x35435a, hover: 0x263242, ink: 0xe8edf4, soft: 0xa3afc0, knob: 0x6f7f95, sail: 0xc3d8f2, on_sail: 0x10151d }),
    ("black", Theme { ground: 0x000000, panel: 0x0b0b0b, raised: 0x161616, line: 0x383838, hover: 0x242424, ink: 0xf4f4f4, soft: 0xacacac, knob: 0x7c7c7c, sail: 0xe6e0d8, on_sail: 0x000000 }),
    ("paper", Theme { ground: 0xf7f3ec, panel: 0xece6dc, raised: 0xfffdf9, line: 0xc6bcae, hover: 0xddd5c8, ink: 0x2a2622, soft: 0x6a6158, knob: 0x8f8478, sail: 0x4b423a, on_sail: 0xfdf9f2 }),
    ("contrast", Theme { ground: 0x000000, panel: 0x000000, raised: 0x000000, line: 0xffffff, hover: 0x3a3a00, ink: 0xffffff, soft: 0xffffff, knob: 0xffffff, sail: 0xffee00, on_sail: 0x000000 }),
];

pub const ACCENTS: &[(&str, u32)] = &[("coral", 0xf0644a), ("sea", 0x35a7c4), ("moss", 0x79a83f), ("gold", 0xe0a526), ("violet", 0xa07be0)];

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
            l.set_sail($crate::look::rgb(t.sail));
            l.set_on_sail($crate::look::rgb(t.on_sail));
            l.set_coral($crate::look::rgb($accent));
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
            assert!(contrast(t.on_sail, t.sail) >= 7.0, "{name} chosen row");
        }
        for (name, a) in ACCENTS {
            assert!(contrast(0x211f1f, *a) >= 4.5, "{name} {:.1}", contrast(0x211f1f, *a));
        }
    }
}
