//! Every setting in one table. It fills the preferences window, the saved file and the player.
//!
//! Keys starting with `mpv.` are mpv properties, `vf.` and `af.` switch filters on, and the rest
//! belong to the app.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub enum Kind {
    Switch,
    Pick(&'static [(&'static str, &'static str)]),
    Range(f32, f32, f32, &'static str),
    Text,
}
use Kind::*;

pub struct Opt {
    pub page: &'static str,
    pub key: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub default: &'static str,
}

const fn o(page: &'static str, key: &'static str, name: &'static str, help: &'static str, kind: Kind, default: &'static str) -> Opt {
    Opt { page, key, name, help, kind, default }
}

const SECONDS: &[(&str, &str)] = &[("1 second", "1"), ("3 seconds", "3"), ("5 seconds", "5"), ("10 seconds", "10"), ("15 seconds", "15"), ("30 seconds", "30"), ("1 minute", "60"), ("5 minutes", "300"), ("10 minutes", "600")];
const SCALERS: &[(&str, &str)] = &[("Fast", "bilinear"), ("Balanced", "spline36"), ("Sharp", "lanczos"), ("Very sharp", "ewa_lanczossharp"), ("Soft", "mitchell"), ("Pixel exact", "nearest")];
const MOUSE: &[(&str, &str)] = &[("Play or pause", "play"), ("Full screen", "fullscreen"), ("Menu", "menu"), ("Playlist", "playlist"), ("Mute", "mute"), ("Nothing", "")];
const COLORS: &[(&str, &str)] = &[("White", "#FFFFFF"), ("Yellow", "#FFE97A"), ("Cream", "#F3D9B8"), ("Light blue", "#9AD8FF"), ("Light green", "#B5F0A8"), ("Gray", "#C8C8C8")];

pub const OPTIONS: &[Opt] = &[
    o("Playback", "resume", "Resume where I stopped", "For files longer than five minutes", Switch, "yes"),
    o("Playback", "autoplay", "Play the next file", "Continue through the playlist", Switch, "yes"),
    o("Playback", "repeat", "Repeat", "", Pick(&[("Off", "off"), ("This file", "one"), ("Whole playlist", "all")]), "off"),
    o("Playback", "shuffle", "Shuffle", "Play the list in random order", Switch, "no"),
    o("Playback", "at-end", "When the list ends", "", Pick(&[("Do nothing", "none"), ("Close the file", "stop"), ("Quit", "quit"), ("Sleep", "sleep"), ("Shut down", "poweroff")]), "none"),
    o("Playback", "skip-short", "Short skip", "Left and right arrow keys", Pick(SECONDS), "5"),
    o("Playback", "skip-medium", "Medium skip", "With Ctrl", Pick(SECONDS), "30"),
    o("Playback", "skip-long", "Long skip", "With Shift", Pick(SECONDS), "60"),
    o("Playback", "mpv.hr-seek", "Exact seeking", "Slower, but lands on the exact frame", Pick(&[("When needed", "default"), ("Always", "yes"), ("Never", "no")]), "default"),
    o("Playback", "thumbnails", "Seek thumbnails", "Pictures above the seek bar", Switch, "yes"),
    o("Playback", "chapter-marks", "Chapter marks", "Show them on the seek bar", Switch, "yes"),
    o("Playback", "mpv.audio-pitch-correction", "Keep pitch when speed changes", "Voices stay natural", Switch, "yes"),
    o("Playback", "mpv.gapless-audio", "No gaps between tracks", "", Pick(&[("Same format only", "weak"), ("Always", "yes"), ("Off", "no")]), "weak"),
    o("Playback", "pause-minimised", "Pause when minimised", "", Switch, "no"),
    o("Playback", "stay-awake", "Keep the screen on", "While a video plays", Switch, "yes"),
    o("Playback", "folder", "Add the whole folder", "When one file is opened", Switch, "no"),

    o("Video", "mpv.hwdec", "Decode on", "The graphics card uses less power", Pick(&[("Automatic", "auto-safe"), ("NVIDIA", "nvdec"), ("Vulkan", "vulkan"), ("VA-API (Intel, AMD)", "vaapi"), ("Processor", "no")]), "auto-safe"),
    o("Video", "mpv.scale", "Enlarging", "When the video is smaller than the window", Pick(SCALERS), "spline36"),
    o("Video", "mpv.dscale", "Shrinking", "When the video is larger than the window", Pick(SCALERS), "mitchell"),
    o("Video", "mpv.cscale", "Color enlarging", "", Pick(SCALERS), "bilinear"),
    o("Video", "mpv.deinterlace", "Deinterlace", "For TV and DVD video with comb lines", Pick(&[("Automatic", "auto"), ("On", "yes"), ("Off", "no")]), "auto"),
    o("Video", "mpv.deband", "Smooth banding", "Hides steps in skies and shadows", Switch, "no"),
    o("Video", "mpv.dither-depth", "Dither", "Finer gradients on the display", Pick(&[("Automatic", "auto"), ("8 bit", "8"), ("10 bit", "10"), ("Off", "no")]), "auto"),
    o("Video", "mpv.tone-mapping", "HDR to normal screen", "How bright scenes are fitted", Pick(&[("Automatic", "auto"), ("BT.2390", "bt.2390"), ("BT.2446a", "bt.2446a"), ("Hable", "hable"), ("Mobius", "mobius"), ("Reinhard", "reinhard"), ("Cut off", "clip")]), "auto"),
    o("Video", "mpv.hdr-compute-peak", "Measure HDR brightness", "Per scene, on the graphics card", Pick(&[("Automatic", "auto"), ("On", "yes"), ("Off", "no")]), "auto"),
    o("Video", "mpv.target-prim", "Screen colors", "", Pick(&[("Automatic", "auto"), ("sRGB", "bt.709"), ("Display P3", "display-p3"), ("BT.2020", "bt.2020")]), "auto"),
    o("Video", "shaders", "Shader files", "mpv GLSL shaders, separated by colons", Text, ""),
    o("Video", "mpv.video-sync", "Frame timing", "", Pick(&[("Follow sound", "audio"), ("Follow the display", "display-resample")]), "audio"),

    o("Picture", "mpv.video-rotate", "Rotate", "", Pick(&[("As recorded", "0"), ("90°", "90"), ("180°", "180"), ("270°", "270")]), "0"),
    o("Picture", "vf.hflip", "Mirror", "Left to right", Switch, "no"),
    o("Picture", "vf.vflip", "Upside down", "", Switch, "no"),
    o("Picture", "mpv.keepaspect", "Keep the shape", "Off stretches the video to the window", Switch, "yes"),
    o("Picture", "mpv.panscan", "Fill by cropping", "0 shows everything, 1 fills the window", Range(0.0, 1.0, 0.05, ""), "0"),
    o("Picture", "mpv.video-zoom", "Zoom", "", Range(-2.0, 3.0, 0.05, ""), "0"),
    o("Picture", "mpv.video-pan-x", "Move sideways", "", Range(-1.0, 1.0, 0.01, ""), "0"),
    o("Picture", "mpv.video-pan-y", "Move up or down", "", Range(-1.0, 1.0, 0.01, ""), "0"),
    o("Picture", "mpv.video-margin-ratio-bottom", "Space below for subtitles", "", Range(0.0, 0.3, 0.05, ""), "0"),
    o("Picture", "vf.crop", "Trim to shape", "", Pick(&[("Off", "no"), ("4:3", "4/3"), ("16:9", "16/9"), ("16:10", "16/10"), ("1.85:1", "1.85"), ("2.35:1", "2.35")]), "no"),
    o("Picture", "vf.pad", "Extend to shape", "Adds black bars", Pick(&[("Off", "no"), ("4:3", "4/3"), ("16:9", "16/9"), ("16:10", "16/10"), ("1.85:1", "1.85"), ("2.35:1", "2.35")]), "no"),

    o("Effects", "vf.sharpen", "Sharpen", "", Range(0.0, 3.0, 0.1, ""), "0"),
    o("Effects", "vf.soften", "Soften", "", Range(0.0, 5.0, 0.1, ""), "0"),
    o("Effects", "vf.denoise", "Remove noise", "Keeps moving detail", Range(0.0, 15.0, 0.5, ""), "0"),
    o("Effects", "vf.temporal", "Steady noise across frames", "", Switch, "no"),
    o("Effects", "vf.deblock", "Hide compression blocks", "", Switch, "no"),
    o("Effects", "vf.gradfun", "Smooth gradients", "", Switch, "no"),
    o("Effects", "vf.autolevel", "Automatic levels", "Stretches dark and bright parts", Switch, "no"),
    o("Effects", "vf.gray", "Black and white", "", Switch, "no"),
    o("Effects", "vf.negative", "Negative", "", Switch, "no"),
    o("Effects", "vf.double", "Double the frame rate", "Smoother motion, heavy on the processor", Switch, "no"),

    o("Sound", "mpv.audio-device", "Output", "Name from the sound system, or auto", Text, "auto"),
    o("Sound", "mpv.audio-channels", "Speakers", "", Pick(&[("Automatic", "auto-safe"), ("Stereo", "stereo"), ("Mono", "mono"), ("5.1", "5.1"), ("7.1", "7.1")]), "auto-safe"),
    o("Sound", "mpv.audio-spdif", "Pass through to a receiver", "", Pick(&[("Off", ""), ("Dolby and DTS", "ac3,dts"), ("All formats", "ac3,eac3,dts,dts-hd,truehd")]), ""),
    o("Sound", "mpv.audio-exclusive", "Exclusive output", "Other apps go silent", Switch, "no"),
    o("Sound", "mpv.audio-samplerate", "Sample rate", "", Pick(&[("As recorded", "0"), ("44.1 kHz", "44100"), ("48 kHz", "48000"), ("96 kHz", "96000"), ("192 kHz", "192000")]), "0"),
    o("Sound", "mpv.volume-max", "Loudest volume", "Above 100% may distort", Pick(&[("100%", "100"), ("150%", "150"), ("200%", "200"), ("400%", "400")]), "150"),
    o("Sound", "eq-preset", "Equalizer preset", "", Pick(&[("My own", "own"), ("Flat", "flat"), ("Bass", "bass"), ("Treble", "treble"), ("Voice", "voice"), ("Film", "film"), ("Rock", "rock"), ("Night", "night")]), "own"),
    o("Sound", "af.normalize", "Even out loudness", "Quiet speech, loud action", Switch, "no"),
    o("Sound", "af.compress", "Night mode", "Narrows loud and quiet", Switch, "no"),
    o("Sound", "af.pitch", "Pitch", "Half tones", Range(-12.0, 12.0, 1.0, ""), "0"),
    o("Sound", "af.voice", "Remove the voice", "For karaoke, needs stereo", Switch, "no"),
    o("Sound", "af.crossfeed", "Headphone crossfeed", "", Switch, "no"),
    o("Sound", "af.wide", "Wider stereo", "", Switch, "no"),
    o("Sound", "af.crystal", "Clearer detail", "", Switch, "no"),
    o("Sound", "af.echo", "Echo", "", Switch, "no"),
    o("Sound", "af.swap", "Swap left and right", "", Switch, "no"),
    o("Sound", "mpv.audio-file-auto", "Load matching sound files", "", Pick(&[("Off", "no"), ("Same name", "exact"), ("Similar name", "fuzzy")]), "exact"),
    o("Sound", "mpv.alang", "First language", "Codes such as en,tr", Text, ""),

    o("Subtitles", "mpv.sub-auto", "Load matching files", "From the same folder", Pick(&[("Same name", "exact"), ("Similar name", "fuzzy"), ("Every file", "all"), ("Off", "no")]), "fuzzy"),
    o("Subtitles", "mpv.slang", "First language", "Codes such as en,tr", Text, ""),
    o("Subtitles", "mpv.sub-font", "Font", "", Text, "Barlow"),
    o("Subtitles", "mpv.sub-font-size", "Size", "", Range(16.0, 100.0, 1.0, ""), "46"),
    o("Subtitles", "mpv.sub-color", "Color", "", Pick(COLORS), "#FFFFFF"),
    o("Subtitles", "mpv.sub-outline-size", "Outline", "", Range(0.0, 8.0, 0.5, ""), "2.5"),
    o("Subtitles", "mpv.sub-shadow-offset", "Shadow", "", Range(0.0, 8.0, 0.5, ""), "0"),
    o("Subtitles", "mpv.sub-border-style", "Background", "", Pick(&[("None", "outline-and-shadow"), ("Box per line", "opaque-box"), ("One box", "background-box")]), "outline-and-shadow"),
    o("Subtitles", "mpv.sub-bold", "Bold", "", Switch, "no"),
    o("Subtitles", "mpv.sub-align-x", "Align", "", Pick(&[("Center", "center"), ("Left", "left"), ("Right", "right")]), "center"),
    o("Subtitles", "mpv.sub-ass-override", "Styles set in the file", "", Pick(&[("Use them", "scale"), ("Use mine", "force"), ("Plain text", "strip")]), "scale"),
    o("Subtitles", "mpv.sub-use-margins", "Allow in the black bars", "", Switch, "yes"),
    o("Subtitles", "mpv.blend-subtitles", "Draw inside the video", "", Pick(&[("No", "no"), ("At window size", "yes"), ("At video size", "video")]), "no"),
    o("Subtitles", "mpv.sub-codepage", "Text encoding", "For old files with wrong letters", Pick(&[("Automatic", "auto"), ("UTF-8", "utf-8"), ("Western", "cp1252"), ("Turkish", "cp1254"), ("Arabic", "cp1256"), ("Cyrillic", "cp1251"), ("Greek", "cp1253"), ("Korean", "cp949"), ("Japanese", "shift-jis"), ("Chinese", "gb18030")]), "auto"),
    o("Subtitles", "mpv.sub-fix-timing", "Close short gaps", "", Switch, "no"),

    o("VR and 3D", "vr-detect", "Detect from the file name", "", Switch, "yes"),
    o("VR and 3D", "vr-output", "3D output for new files", "", Pick(&[("Left eye", "0"), ("Side by side", "2"), ("Top and bottom", "3"), ("Alternate rows", "4"), ("Checkerboard", "6"), ("Red/cyan glasses", "8")]), "0"),
    o("VR and 3D", "vr-angle", "Starting view angle", "", Range(50.0, 130.0, 5.0, "°"), "90"),
    o("VR and 3D", "vr-invert", "Drag moves the camera", "Instead of the picture", Switch, "no"),

    o("Mouse", "click", "Click", "Over the picture", Pick(MOUSE), "play"),
    o("Mouse", "double-click", "Double click", "", Pick(MOUSE), "fullscreen"),
    o("Mouse", "middle-click", "Middle click", "", Pick(MOUSE), "mute"),
    o("Mouse", "wheel", "Wheel", "Ctrl and wheel changes the view angle in VR", Pick(&[("Volume", "volume"), ("Seek", "seek"), ("Nothing", "")]), "volume"),
    o("Mouse", "hide-after", "Hide the pointer after", "In full screen", Pick(&[("1 second", "1"), ("2 seconds", "2"), ("5 seconds", "5"), ("Never", "0")]), "2"),

    o("Files", "history", "Remember what I played", "Kept on this computer only", Switch, "yes"),
    o("Files", "pictures", "Folder for saved frames", "Empty uses Pictures/TopPlayer", Text, ""),
    o("Files", "mpv.screenshot-format", "Saved frame format", "", Pick(&[("PNG", "png"), ("JPEG", "jpg"), ("WebP", "webp"), ("AVIF", "avif")]), "png"),
    o("Files", "mpv.demuxer-max-bytes", "Read ahead", "Helps on slow networks", Pick(&[("50 MB", "50MiB"), ("150 MB", "150MiB"), ("500 MB", "500MiB"), ("1 GB", "1GiB")]), "150MiB"),
    o("Files", "mpv.ytdl-format", "Web video quality", "Needs yt-dlp", Pick(&[("Best", "bestvideo+bestaudio/best"), ("Up to 1080p", "bestvideo[height<=1080]+bestaudio/best"), ("Up to 720p", "bestvideo[height<=720]+bestaudio/best"), ("Sound only", "bestaudio/best")]), "bestvideo+bestaudio/best"),
    o("Files", "mpv.http-proxy", "Web proxy", "Such as http://host:port", Text, ""),
];

pub const EQ: [(&str, [f32; 10]); 7] = [
    ("flat", [0.0; 10]),
    ("bass", [7.0, 6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("treble", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0, 7.0]),
    ("voice", [-4.0, -3.0, -1.0, 1.0, 3.0, 4.0, 4.0, 3.0, 0.0, -2.0]),
    ("film", [4.0, 4.0, 2.0, 0.0, 0.0, 1.0, 2.0, 2.0, 3.0, 2.0]),
    ("rock", [5.0, 4.0, 2.0, -1.0, -2.0, -1.0, 2.0, 4.0, 5.0, 5.0]),
    ("night", [-6.0, -5.0, -3.0, 0.0, 2.0, 3.0, 3.0, 1.0, -2.0, -4.0]),
];

pub fn find(key: &str) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.key == key)
}

/// Saved values that differ from the defaults, plus custom keys as `key.ACTION`.
pub struct Store {
    values: BTreeMap<String, String>,
    path: PathBuf,
}

impl Store {
    pub fn load(path: PathBuf) -> Self {
        let values = std::fs::read_to_string(&path).ok().and_then(|t| toml::from_str(&t).map_err(|e| eprintln!("{}: {e}", path.display())).ok()).unwrap_or_default();
        Self { values, path }
    }

    pub fn get(&self, key: &str) -> String {
        self.values.get(key).cloned().unwrap_or_else(|| find(key).map_or("", |o| o.default).to_string())
    }

    pub fn custom(&self, key: &str) -> Option<&String> {
        self.values.get(key)
    }

    pub fn set(&mut self, key: &str, value: &str) {
        if find(key).is_some_and(|o| o.default == value) {
            self.values.remove(key);
        } else {
            self.values.insert(key.into(), value.into());
        }
        self.save();
    }

    pub fn reset(&mut self, keep: impl Fn(&str) -> bool) {
        self.values.retain(|k, _| keep(k));
        self.save();
    }

    fn save(&self) {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(self.path.parent().unwrap_or(&self.path))?;
            // Write beside, then swap, so a crash cannot leave half a file.
            let part = self.path.with_extension("part");
            std::fs::write(&part, toml::to_string_pretty(&self.values).unwrap_or_default())?;
            std::fs::rename(part, &self.path)
        };
        if let Err(e) = write() {
            eprintln!("Could not save settings: {e}");
        }
    }

    /// The video filter chain for the current effects, empty when none is on.
    pub fn video_filters(&self) -> String {
        let on = |k: &str| self.get(k) == "yes";
        let n = |k: &str| self.get(k).parse::<f32>().unwrap_or(0.0);
        let mut f: Vec<String> = Vec::new();
        let shape = |k: &str| Some(self.get(k)).filter(|v| v != "no");
        if on("vf.deblock") { f.push("deblock=filter=strong:block=8".into()) }
        if n("vf.denoise") > 0.0 { f.push(format!("hqdn3d={}", n("vf.denoise"))) }
        if on("vf.temporal") { f.push("atadenoise".into()) }
        if n("vf.soften") > 0.0 { f.push(format!("gblur=sigma={}", n("vf.soften"))) }
        if n("vf.sharpen") > 0.0 { f.push(format!("unsharp=5:5:{}", n("vf.sharpen"))) }
        if on("vf.gradfun") { f.push("gradfun".into()) }
        if on("vf.autolevel") { f.push("normalize=smoothing=30:independence=0".into()) }
        if on("vf.gray") { f.push("hue=s=0".into()) }
        if on("vf.negative") { f.push("negate".into()) }
        if let Some(a) = shape("vf.crop") { f.push(format!("crop=w='min(iw,ih*{a})':h='min(ih,iw/({a}))'")) }
        if let Some(a) = shape("vf.pad") { f.push(format!("pad=w='max(iw,ih*{a})':h='max(ih,iw/({a}))':x=-1:y=-1")) }
        if on("vf.hflip") { f.push("hflip".into()) }
        if on("vf.vflip") { f.push("vflip".into()) }
        if on("vf.double") { f.push("minterpolate=fps=2*source_fps:mi_mode=blend".into()) }
        if f.is_empty() { String::new() } else { format!("lavfi=[{}]", f.join(",")) }
    }

    /// The sound filter chain, with equalizer gains in decibels at the given frequencies.
    pub fn sound_filters(&self, eq: &[(u32, f32)]) -> String {
        let on = |k: &str| self.get(k) == "yes";
        let mut f: Vec<String> = eq.iter().filter(|(_, g)| *g != 0.0).map(|(hz, g)| format!("equalizer=f={hz}:t=o:w=1:g={g}")).collect();
        if on("af.normalize") { f.push("dynaudnorm=f=250:g=15".into()) }
        if on("af.compress") { f.push("acompressor=threshold=0.08:ratio=6:makeup=3".into()) }
        if on("af.voice") { f.push("stereotools=mlev=0.03".into()) }
        if on("af.crossfeed") { f.push("crossfeed".into()) }
        if on("af.wide") { f.push("extrastereo=m=1.8".into()) }
        if on("af.crystal") { f.push("crystalizer=i=2".into()) }
        if on("af.echo") { f.push("aecho=0.8:0.85:60:0.35".into()) }
        if on("af.swap") { f.push("channelmap=1|0".into()) }
        let half_tones = self.get("af.pitch").parse::<f32>().unwrap_or(0.0);
        let mut chain = Vec::new();
        if !f.is_empty() { chain.push(format!("lavfi=[{}]", f.join(","))) }
        if half_tones != 0.0 { chain.push(format!("rubberband=pitch-scale={:.5}", 2f32.powf(half_tones / 12.0))) }
        chain.join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use topplayer_core::{Event, Player};

    fn wait(p: &Player, event: Event) -> bool {
        (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            p.events().contains(&event)
        })
    }

    fn player() -> Player {
        let p = Player::new(&[("vo", "null"), ("ao", "null"), ("config", "no"), ("ytdl", "no")]).unwrap();
        p.command(&["loadfile", "av://lavfi:testsrc=size=320x180:rate=30:duration=60[out0];sine=duration=60,aformat=channel_layouts=stereo[out1]"]).unwrap();
        assert!(wait(&p, Event::Restarted));
        p
    }

    fn store() -> Store {
        Store { values: BTreeMap::new(), path: std::env::temp_dir().join(format!("topplayer-test-{:?}/settings.toml", std::thread::current().id())) }
    }

    /// mpv must know every option in the table and accept every value it offers.
    #[test]
    fn mpv_accepts_every_value() {
        let p = player();
        let mut bad = Vec::new();
        for o in OPTIONS {
            let Some(name) = o.key.strip_prefix("mpv.") else { continue };
            let values: Vec<String> = match &o.kind {
                Switch => vec!["yes".into(), "no".into()],
                Pick(list) => list.iter().map(|v| v.1.to_string()).collect(),
                Range(min, max, ..) => vec![min.to_string(), max.to_string()],
                Text => vec![],
            };
            for v in values.iter().map(String::as_str).chain([o.default]) {
                if let Err(e) = p.set(name, v) {
                    bad.push(e.to_string());
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Each filter is switched on alone and must keep playing.
    #[test]
    fn every_filter_runs() {
        let p = player();
        let mut bad = Vec::new();
        for o in OPTIONS.iter().filter(|o| o.key.starts_with("vf.") || o.key.starts_with("af.")) {
            let mut s = store();
            let value = match &o.kind {
                Switch => "yes".to_string(),
                Pick(list) => list[1].1.into(),
                Range(_, max, ..) => (max / 2.0).to_string(),
                Text => continue,
            };
            s.values.insert(o.key.into(), value);
            let (prop, chain) = if o.key.starts_with("vf.") { ("vf", s.video_filters()) } else { ("af", s.sound_filters(&[])) };
            assert!(!chain.is_empty(), "{} makes no filter", o.key);
            let ok = p.set(prop, &chain).is_ok() && p.command(&["seek", "1", "absolute"]).is_ok() && wait(&p, Event::Restarted);
            // mpv drops a chain that fails while running.
            std::thread::sleep(std::time::Duration::from_millis(80));
            if !ok || p.get(prop).unwrap_or_default().is_empty() || p.number("time-pos").is_none() {
                bad.push(format!("{}: {chain}", o.key));
            }
            p.set(prop, "").ok();
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn only_changes_are_saved() {
        let mut s = store();
        s.set("skip-short", "10");
        s.set("resume", "yes");
        let again = Store::load(s.path.clone());
        assert_eq!(again.get("skip-short"), "10");
        assert_eq!(again.values.len(), 1);
        s.set("skip-short", "5");
        assert!(Store::load(s.path.clone()).values.is_empty());
        std::fs::remove_dir_all(s.path.parent().unwrap()).ok();
    }
}
