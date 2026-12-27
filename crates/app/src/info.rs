//! The readout beside the clock, and the full information sheet.

use crate::{App, Badge, clock, model, outputs, projections, title_of};
use crate::lang::{tr, trf};
use slint::Model;

/// Short codec names, the way they are usually written.
fn codec(name: &str) -> String {
    let known = [
        ("h264", "H264"), ("hevc", "HEVC"), ("mpeg2video", "MPEG2"), ("mpeg1video", "MPEG1"), ("mpeg4", "MPEG4"), ("msmpeg4v3", "DivX3"), ("wmv3", "WMV9"), ("vc1", "VC-1"), ("rawvideo", "RAW"), ("mjpeg", "MJPEG"),
        ("dts", "DTS"), ("truehd", "TrueHD"), ("opus", "Opus"), ("vorbis", "Vorbis"), ("wmav2", "WMA"), ("ac3", "AC3"), ("eac3", "EAC3"),
    ];
    match known.iter().find(|k| k.0 == name) {
        Some(k) => k.1.into(),
        None if name.starts_with("pcm") => "PCM".into(),
        None => name.to_uppercase(),
    }
}

/// Bits per color from a pixel format name such as `yuv420p10` or `p010`.
fn bits(format: &str) -> u32 {
    let format = format.trim_end_matches("le").trim_end_matches("be");
    if let Some(n) = format.strip_prefix("p0") {
        return n.parse().unwrap_or(8);
    }
    format.rsplit_once('p').and_then(|(_, n)| n.parse().ok()).filter(|n| (9..=16).contains(n)).unwrap_or(8)
}

impl App {
    pub fn show_badges(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let badges = self.badges();
        let old = ui.get_badges();
        if old.row_count() != badges.len() || !old.iter().eq(badges.iter().cloned()) {
            ui.set_badges(model(badges));
        }
    }

    fn badges(&self) -> Vec<Badge> {
        let p = &self.player;
        let t = |name: &str| p.get(name).unwrap_or_default();
        let badge = |id: &str, text: String, help: String, strong: bool| Badge { id: id.into(), text: text.into(), help: help.into(), strong };
        let mut out = Vec::new();
        let (w, h) = self.state.borrow().eyes.as_ref().map_or_else(|| self.source(), |f| (f.eye().0 as i32, f.eye().1 as i32));
        let both = self.state.borrow().eyes.clone();
        let name = both.as_ref().map_or_else(|| codec(&t("video-format")), |f| f.format().into());
        // Pictures drawn for music have no format of their own.
        if w > 0 && !name.is_empty() {
            let decoder = t("hwdec-current");
            let hard = !["", "no"].contains(&decoder.as_str());
            let help = if both.is_some() { tr("Both eyes are decoded by the processor") } else if hard { format!("{} ({decoder})", tr("Decoded by the graphics card. Click to use the processor")) } else { tr("Decoded by the processor. Click to use the graphics card") };
            out.push(badge("decoder", if hard { "H/W" } else { "S/W" }.into(), help, hard));
            let format = Some(t("video-params/hw-pixelformat")).filter(|f| !f.is_empty()).unwrap_or_else(|| t("video-params/pixelformat"));
            let depth = bits(&format);
            let fps = p.number("container-fps").unwrap_or(0.0);
            let help = format!("{w}x{h}, {} fps, {format}", (fps * 1000.0).round() / 1000.0);
            out.push(badge("info", if depth > 8 { format!("{name} {depth}-bit") } else { name }, help.clone(), false));
            out.push(badge("info", format!("{w}×{h}"), help, false));
            let hdr = match (t("video-params/colormatrix").as_str(), t("video-params/gamma").as_str()) {
                ("dolbyvision", _) => "Dolby Vision",
                (_, "pq") => "HDR10",
                (_, "hlg") => "HLG",
                _ => "",
            };
            if !hdr.is_empty() {
                let help = self.hdr_peak.get().map_or_else(|| tr("Shown in normal brightness range"), |n| trf("Shown in HDR, up to {} nits", &[&n.to_string()]));
                out.push(badge("info", hdr.into(), help, self.hdr_peak.get().is_some()));
            }
        }
        let sound = t("audio-codec-name");
        if !sound.is_empty() {
            let speakers = match p.number("audio-params/channel-count").unwrap_or(0.0) as i32 {
                0 => String::new(),
                1 => " 1.0".into(),
                2 => " 2.0".into(),
                n => Some(t("audio-params/hr-channels")).filter(|c| c.starts_with(|c: char| c.is_ascii_digit())).map_or(format!(" {n}ch"), |c| format!(" {}", c.split('(').next().unwrap_or(&c))),
            };
            let rate = p.number("audio-params/samplerate").unwrap_or(0.0) / 1000.0;
            out.push(badge("next-sound", codec(&sound) + &speakers, format!("{rate} kHz. {}", tr("Click for the next sound track")), false));
        } else if !self.tracks("audio").is_empty() {
            // Turned off from the menu. The label stays, so a click brings the sound back.
            out.push(badge("next-sound", tr("Sound off"), tr("Click for the next sound track"), false));
        }
        let vr = self.state.borrow().vr;
        if vr.is_active() {
            let name = projections().iter().find(|p| p.1 == vr.projection && p.1.is_vr()).map_or(String::new(), |p| format!("VR {} ", tr(p.0)));
            let stereo = if vr.layout == topplayer_vr::Layout::Mono { "" } else { "3D" };
            out.push(badge("vr-panel", format!("{name}{stereo}").trim().into(), tr("VR and 3D settings"), false));
        }
        out
    }

    pub fn facts(&self) -> String {
        let p = &self.player;
        let t = |name: &str| p.get(name).unwrap_or_else(|| "-".into());
        let n = |name: &str| p.number(name).unwrap_or(0.0);
        let mut lines = vec![
            title_of(&self.playing_path()),
            format!("{} / {}, {}", clock(n("time-pos")), clock(n("duration")), t("file-format")),
            format!("{}: {} {}x{}, {:.3} fps, {:.1} Mbit/s", tr("Video"), t("video-codec"), t("video-params/w"), t("video-params/h"), n("container-fps"), n("video-bitrate") / 1e6),
            format!("{}: {}, {}, {}", tr("Colors"), t("video-params/pixelformat"), t("video-params/colormatrix"), t("video-params/gamma")),
            format!("{}: {}, {}: {}", tr("Decoder"), t("hwdec-current"), tr("dropped frames"), n("frame-drop-count") + n("decoder-frame-drop-count")),
            format!("{}: {}, {} Hz, {}, {:.0} kbit/s", tr("Sound"), t("audio-codec"), t("audio-params/samplerate"), t("audio-params/channels"), n("audio-bitrate") / 1e3),
        ];
        if matches!(t("video-params/gamma").as_str(), "pq" | "hlg") {
            let screen = self.screen.borrow_mut().as_mut().and_then(|s| s.range()).unwrap_or_default();
            let now = self.hdr_peak.get().map_or_else(|| tr("off"), |n| format!("{n} nits"));
            lines.push(format!("HDR: {now}, {}: {:.0} nits, {}: {:.0} nits", tr("screen"), screen.peak, tr("desktop white"), screen.white));
        }
        let vr = self.state.borrow().vr;
        if vr.is_active() {
            let name = projections().iter().find(|p| p.1 == vr.projection).map_or("", |p| p.0);
            let out = outputs().into_iter().find(|o| o.1 == vr.output).map_or(String::new(), |o| o.0);
            lines.push(format!("VR: {}, 3D: {:?}, {}: {}", tr(name), vr.layout, tr("3D output"), tr(&out)));
            lines.push(format!("{:.0}°, {:.0}°, {}: {:.0}°", vr.camera.yaw, vr.camera.pitch, tr("View angle"), vr.camera.fov));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_formats() {
        for (name, want) in [("yuv420p", 8), ("yuv420p10", 10), ("yuv420p10le", 10), ("p010", 10), ("p016le", 16), ("nv12", 8), ("yuv444p12", 12), ("cuda", 8)] {
            assert_eq!(super::bits(name), want, "{name}");
        }
        assert_eq!(super::codec("pcm_s16le"), "PCM");
        assert_eq!(super::codec("av1"), "AV1");
    }
}
