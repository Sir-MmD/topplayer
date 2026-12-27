//! Find the VR and 3D format, from what the file says about itself or from its name.

use crate::{Layout, Projection};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Detected {
    pub projection: Projection,
    pub layout: Layout,
    pub swap_eyes: bool,
}

/// `frame` is the source size in pixels, used when the name says "VR" but not which kind.
pub fn from_name(name: &str, frame: Option<(u32, u32)>) -> Detected {
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s).to_lowercase();
    let words: Vec<&str> = stem.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));

    let mut out = Detected::default();
    if has(&["rl", "sbsr"]) {
        (out.layout, out.swap_eyes) = (Layout::SideBySide, true);
    } else if has(&["ba", "bt"]) {
        (out.layout, out.swap_eyes) = (Layout::TopBottom, true);
    } else if has(&["sbs", "hsbs", "fsbs", "lr", "3dh", "sidebyside"]) {
        out.layout = Layout::SideBySide;
    } else if has(&["tab", "htab", "ftab", "ou", "hou", "tb", "ab", "3dv", "overunder", "topbottom"]) {
        out.layout = Layout::TopBottom;
    }

    out.projection = if has(&["eac"]) {
        Projection::Eac
    } else if has(&["cubemap", "cube"]) {
        Projection::Cubemap
    } else if has(&["mkx200", "vrca220", "rf52", "fisheye", "fisheye190"]) {
        let lens = if has(&["mkx200"]) { 200.0 } else if has(&["vrca220"]) { 220.0 } else if has(&["rf52", "fisheye190"]) { 190.0 } else { 180.0 };
        Projection::Fisheye { lens }
    } else if has(&["180", "vr180", "180x180", "180vr"]) {
        Projection::Equirect180
    } else if has(&["360", "vr360", "360vr", "equirect", "equirectangular"]) {
        Projection::Equirect360
    } else if has(&["vr"]) {
        // Two square eyes side by side is the usual 180 degree export.
        match frame {
            Some((w, h)) if w == 2 * h && out.layout == Layout::SideBySide => Projection::Equirect180,
            _ => Projection::Equirect360,
        }
    } else {
        Projection::Flat
    };
    // VR180 with no layout in the name is stereo side by side when the frame is 2:1.
    if out.projection == Projection::Equirect180 && out.layout == Layout::Mono && frame.is_some_and(|(w, h)| w == 2 * h) {
        out.layout = Layout::SideBySide;
    }
    out
}

/// The words ffprobe uses for spherical and stereo data in the file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tags {
    /// "equirectangular", "half equirectangular", "tiled equirectangular", "cubemap", "fisheye" or nothing.
    pub projection: String,
    /// For tiles: how much of the full turn the picture covers, 0 to 1.
    pub covers: f32,
    /// "side by side", "top and bottom" and others, or nothing.
    pub stereo: String,
    pub inverted: bool,
}

impl Detected {
    /// Metadata wins over the name, each for the part it knows.
    pub fn with(mut self, tags: &Tags) -> Self {
        let stereo = match tags.stereo.as_str() {
            "side by side" | "side by side (quincunx subsampling)" => Some(Layout::SideBySide),
            "top and bottom" => Some(Layout::TopBottom),
            "2D" => Some(Layout::Mono),
            _ => None,
        };
        if let Some(layout) = stereo {
            (self.layout, self.swap_eyes) = (layout, tags.inverted);
        }
        let projection = match tags.projection.as_str() {
            "equirectangular" => Some(Projection::Equirect360),
            "half equirectangular" => Some(Projection::Equirect180),
            "tiled equirectangular" => Some(if tags.covers < 0.6 { Projection::Equirect180 } else { Projection::Equirect360 }),
            "cubemap" => Some(Projection::Cubemap),
            // The tag does not say the lens angle, so a name that does is better.
            "fisheye" if !matches!(self.projection, Projection::Fisheye { .. }) => Some(Projection::Fisheye { lens: 180.0 }),
            "rectilinear" => Some(Projection::Flat),
            _ => None,
        };
        if let Some(projection) = projection {
            self.projection = projection;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        let tag = |projection: &str, covers, stereo: &str, inverted| Tags { projection: projection.into(), covers, stereo: stereo.into(), inverted };
        let plain = Detected::default();
        let vr180 = plain.with(&tag("tiled equirectangular", 0.5, "side by side", false));
        assert_eq!((vr180.projection, vr180.layout), (Projection::Equirect180, Layout::SideBySide));
        // A wrong name does not beat the file, and a name fills in what the file leaves out.
        let named = from_name("Film 360 TB.mp4", None).with(&tag("", 1.0, "side by side", true));
        assert_eq!((named.projection, named.layout, named.swap_eyes), (Projection::Equirect360, Layout::SideBySide, true));
        assert_eq!(from_name("Dive_MKX200.mp4", None).with(&tag("fisheye", 1.0, "", false)).projection, Projection::Fisheye { lens: 200.0 });
        assert_eq!(plain.with(&Tags::default()), plain);
    }

    #[test]
    fn names() {
        let d = |n| from_name(n, None);
        assert_eq!(d("Reef.180.LR.mp4").projection, Projection::Equirect180);
        assert_eq!(d("Reef.180.LR.mp4").layout, Layout::SideBySide);
        assert_eq!(d("/v/Dive_360_TB.mkv").layout, Layout::TopBottom);
        assert_eq!(d("Dive_MKX200.mp4").projection, Projection::Fisheye { lens: 200.0 });
        assert_eq!(d("Film.2012.HSBS.1080p.mkv").layout, Layout::SideBySide);
        assert!(d("Film-RL.mkv").swap_eyes);
        assert_eq!(from_name("clip_vr180.mp4", Some((5760, 2880))).layout, Layout::SideBySide);
        // Ordinary names must stay flat.
        for plain in ["Absolute.mkv", "Lab tour 1080p.mp4", "Cubs win.mp4", "Tabby cat.webm"] {
            assert_eq!(d(plain), Detected::default(), "{plain}");
        }
    }
}
