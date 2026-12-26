//! Guess the VR and 3D format from a file name, for files without metadata.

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

#[cfg(test)]
mod tests {
    use super::*;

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
