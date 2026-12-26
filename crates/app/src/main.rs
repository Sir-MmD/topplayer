mod thumbs;
mod video;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use topplayer_core::{Event, Player};
use topplayer_vr::{AnaglyphColors, AnaglyphStyle, Camera, Layout, Lens, Output, Projection, Settings, from_name};

slint::include_modules!();

const MEDIA: &[&str] = &[
    "mkv", "mp4", "webm", "avi", "mov", "m4v", "ts", "m2ts", "mts", "wmv", "flv", "mpg", "mpeg", "vob", "ogv", "3gp", "insv", "mp3", "flac", "opus", "ogg", "m4a", "wav", "aac", "ape", "wv",
];
const TABS: [&str; 5] = ["Picture", "Sound", "Subtitles", "Playback", "VR and 3D"];
const BANDS: [(&str, u32); 10] = [("31", 31), ("62", 62), ("125", 125), ("250", 250), ("500", 500), ("1k", 1000), ("2k", 2000), ("4k", 4000), ("8k", 8000), ("16k", 16000)];

struct State {
    files: Vec<String>,
    current: Option<usize>,
    filter: String,
    vr: Settings,
    full_eyes: Option<bool>,
    subtitle_depth: f32,
    section: String,
    tab: usize,
    eq: [f32; 10],
    drag: Option<(f32, f32, f32)>,
    notice_until: Option<Instant>,
    last_mouse: Instant,
    preview: Option<f64>,
}

struct App {
    ui: slint::Weak<Main>,
    player: Player,
    state: RefCell<State>,
    screen: RefCell<Option<video::Screen>>,
    thumbs: std::sync::mpsc::Sender<thumbs::Ask>,
    shot: Cell<Option<Instant>>,
    shot_path: Option<PathBuf>,
}

thread_local!(static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) });

/// Run on the interface thread, from any thread.
fn later(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    slint::invoke_from_event_loop(move || {
        let app = APP.with(|a| a.borrow().clone());
        if let Some(app) = app {
            f(&app);
        }
    })
    .ok();
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn title_of(file: &str) -> String {
    if file.contains("://") {
        return file.to_string();
    }
    Path::new(file).file_stem().map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned())
}

/// Media files for a path: itself, or everything playable inside a folder.
fn expand(path: &str) -> Vec<String> {
    if path.contains("://") || !Path::new(path).is_dir() {
        return vec![path.to_string()];
    }
    let mut out: Vec<String> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| MEDIA.contains(&e.to_string_lossy().to_lowercase().as_str())))
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    out.sort_by_key(|p| p.to_lowercase());
    out
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn projections() -> Vec<(&'static str, Projection)> {
    vec![
        ("Flat picture", Projection::Flat),
        ("360°", Projection::Equirect360),
        ("180°", Projection::Equirect180),
        ("Fisheye 180° lens", Projection::Fisheye { lens: 180.0 }),
        ("Fisheye 190° lens", Projection::Fisheye { lens: 190.0 }),
        ("Fisheye 200° lens", Projection::Fisheye { lens: 200.0 }),
        ("Fisheye 220° lens", Projection::Fisheye { lens: 220.0 }),
        ("Cube map", Projection::Cubemap),
        ("Equi-angular cube (EAC)", Projection::Eac),
    ]
}

fn outputs() -> Vec<(String, Output)> {
    let mut out: Vec<(String, Output)> = [
        ("Left eye only", Output::LeftOnly),
        ("Right eye only", Output::RightOnly),
        ("Side by side", Output::SideBySide),
        ("Top and bottom", Output::TopBottom),
        ("Alternate rows", Output::RowInterleaved),
        ("Alternate columns", Output::ColumnInterleaved),
        ("Checkerboard", Output::Checkerboard),
        ("Alternate frames", Output::FrameSequential),
    ]
    .map(|(n, o)| (n.to_string(), o))
    .into();
    use AnaglyphColors::*;
    use AnaglyphStyle::*;
    for (colors, name) in [(RedCyan, "Red/cyan"), (GreenMagenta, "Green/magenta"), (YellowBlue, "Yellow/blue")] {
        for (style, kind) in [(Dubois, "low ghosting"), (Color, "color"), (HalfColor, "half color"), (Gray, "gray")] {
            out.push((format!("{name}, {kind}"), Output::Anaglyph(colors, style)));
        }
    }
    out.push(("Red/blue, gray".into(), Output::Anaglyph(RedBlue, Gray)));
    out.push(("Red/green, gray".into(), Output::Anaglyph(RedGreen, Gray)));
    out
}

impl App {
    fn say(&self, text: impl Into<SharedString>) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_notice(text.into());
            self.state.borrow_mut().notice_until = Some(Instant::now() + Duration::from_millis(1500));
        }
    }

    fn run(&self, args: &[&str]) {
        if let Err(e) = self.player.command(args) {
            self.say(e.to_string());
        }
    }

    fn set(&self, name: &str, value: &str) {
        if let Err(e) = self.player.set(name, value) {
            self.say(e.to_string());
        }
    }

    fn add(&self, paths: Vec<String>, play: bool) {
        let first = {
            let mut s = self.state.borrow_mut();
            let first = s.files.len();
            s.files.extend(paths.iter().flat_map(|p| expand(p)));
            (s.files.len() > first).then_some(first)
        };
        self.show_list();
        if let (true, Some(i)) = (play, first) {
            self.play(i);
        }
    }

    fn play(&self, index: usize) {
        let Some(file) = self.state.borrow().files.get(index).cloned() else { return };
        self.state.borrow_mut().current = Some(index);
        self.set("pause", "no");
        self.run(&["loadfile", &file]);
        self.show_list();
    }

    fn step(&self, by: isize) {
        let (len, current) = {
            let s = self.state.borrow();
            (s.files.len(), s.current)
        };
        if let Some(next) = current.and_then(|c| c.checked_add_signed(by)).filter(|n| *n < len) {
            self.play(next);
        }
    }

    fn show_list(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = self.state.borrow();
        let items = s.files.iter().enumerate().filter(|(_, f)| title_of(f).to_lowercase().contains(&s.filter)).map(|(i, f)| {
            let guess = from_name(f, None);
            let kind = Path::new(f).extension().map_or("link".into(), |e| e.to_string_lossy().to_uppercase());
            let mut meta = kind;
            if let Some((name, _)) = projections().iter().find(|(_, p)| *p == guess.projection && p.is_vr()) {
                meta += &format!(", VR {name}");
            }
            if guess.layout != Layout::Mono {
                meta += ", 3D";
            }
            PlayItem { name: title_of(f).into(), meta: meta.into(), current: s.current == Some(i), index: i as i32 }
        });
        ui.set_items(model(items.collect()));
    }

    fn events(&self) {
        for event in self.player.events() {
            match event {
                Event::FileLoaded => self.loaded(),
                Event::EndFile(Some(error)) => self.say(format!("Could not play this file: {error}")),
                Event::Changed(name) if name == "eof-reached" && self.player.flag("eof-reached") => self.step(1),
                Event::Shutdown => {
                    slint::quit_event_loop().ok();
                }
                _ => {}
            }
        }
        self.refresh();
    }

    fn loaded(&self) {
        let path = self.player.get("path").unwrap_or_default();
        let size = self.source();
        let guess = from_name(&path, (size.0 > 0).then_some((size.0 as u32, size.1 as u32)));
        {
            let mut s = self.state.borrow_mut();
            s.vr.projection = guess.projection;
            s.vr.layout = guess.layout;
            s.vr.swap_eyes = guess.swap_eyes;
            s.vr.camera = Camera::default();
            s.full_eyes = None;
        }
        self.vr_changed();
        self.thumbs.send(thumbs::Ask::Open(path)).ok();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_preview_image(slint::Image::default());
            ui.set_has_file(true);
            let total = self.player.number("duration").unwrap_or(0.0);
            let count = self.player.number("chapter-list/count").unwrap_or(0.0) as usize;
            let marks = (1..count).filter_map(|i| self.player.number(&format!("chapter-list/{i}/time"))).filter(|_| total > 0.0).map(|t| (t / total) as f32);
            ui.set_chapters(model(marks.collect()));
        }
    }

    /// The pointer is over the seek bar at `t` seconds, or left it when negative.
    fn preview(&self, t: f32) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_preview_at(t);
        self.state.borrow_mut().preview = (t >= 0.0).then_some(f64::from(t));
        if t < 0.0 {
            return;
        }
        let t = f64::from(t);
        ui.set_preview_time(clock(t).into());
        let count = self.player.number("chapter-list/count").unwrap_or(0.0) as usize;
        let chapter = (0..count).rev().find(|i| self.player.number(&format!("chapter-list/{i}/time")).is_some_and(|c| c <= t));
        ui.set_preview_chapter(chapter.and_then(|i| self.player.get(&format!("chapter-list/{i}/title"))).unwrap_or_default().into());
        // Links would need a second download, so they only show the time.
        let local = self.player.get("path").is_some_and(|p| !p.contains("://"));
        if local && self.source().0 > 0 {
            self.thumbs.send(thumbs::Ask::At(t)).ok();
        }
    }

    fn show_preview(&self, _t: f64, picture: &thumbs::Picture) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = self.state.borrow();
        if s.preview.is_some() {
            ui.set_preview_image(slint::Image::from_rgba8(thumbs::crop(picture, s.vr.layout, s.vr.projection)));
        }
    }

    fn source(&self) -> (i32, i32) {
        let n = |name| self.player.number(name).unwrap_or(0.0) as i32;
        (n("video-params/w"), n("video-params/h"))
    }

    /// Copy playback state to the window.
    fn refresh(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let p = &self.player;
        let (time, total) = (p.number("time-pos").unwrap_or(0.0), p.number("duration").unwrap_or(0.0));
        ui.set_position(time as f32);
        ui.set_duration(total as f32);
        ui.set_time_text(clock(time).into());
        ui.set_duration_text(clock(total).into());
        let idle = p.flag("idle-active");
        ui.set_playing(!idle && !p.flag("pause"));
        ui.set_volume(p.number("volume").unwrap_or(100.0) as f32);
        ui.set_muted(p.flag("mute"));
        if idle {
            ui.set_has_file(false);
        }
        ui.set_file_title(p.get("path").map_or(String::new(), |f| title_of(&f)).into());
        let (w, h) = self.source();
        let decoder = match p.get("hwdec-current").as_deref() {
            None | Some("no" | "") => "processor decoding".to_string(),
            Some(d) => format!("GPU decoding ({d})"),
        };
        ui.set_info(if w > 0 { format!("{} {w}x{h}, {decoder}", p.get("video-format").unwrap_or_default().to_uppercase()) } else { String::new() }.into());
        ui.set_subtitle(if ui.get_subtitle_mode() > 0 { p.get("sub-text").unwrap_or_default() } else { String::new() }.into());
        let mut s = self.state.borrow_mut();
        let away = ui.get_full() && ui.get_playing() && !ui.get_show_menu() && s.last_mouse.elapsed() > Duration::from_secs(2);
        ui.set_hide_cursor(away);
        if s.notice_until.is_some_and(|t| t < Instant::now()) {
            s.notice_until = None;
            ui.set_notice("".into());
        }
    }

    /// Apply VR and 3D settings to mpv and the window.
    fn vr_changed(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (vr, depth) = {
            let s = self.state.borrow();
            (s.vr, s.subtitle_depth)
        };
        let active = vr.is_active();
        // mpv fills the whole texture and leaves subtitles to us, so they are not warped.
        self.player.set("keepaspect", if active { "no" } else { "yes" }).ok();
        self.player.set("sub-visibility", if active { "no" } else { "yes" }).ok();
        ui.set_vr(active);
        ui.set_subtitle_mode(video::subtitle_mode(&vr));
        ui.set_subtitle_depth(depth);
        self.show_panels();
        ui.window().request_redraw();
    }

    fn draw(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_has_file() {
            return;
        }
        let scale = ui.window().scale_factor();
        let source = self.source();
        let aspect = self.player.number("video-params/aspect").unwrap_or(1.0) as f32;
        let s = self.state.borrow();
        let frame = video::Frame {
            area: [ui.get_video_x(), ui.get_video_y(), ui.get_video_w(), ui.get_video_h()].map(|v| v * scale),
            window_height: ui.window().size().height as i32,
            source,
            settings: s.vr,
            eye_aspect: video::eye_aspect(aspect, s.vr.layout, s.full_eyes),
        };
        drop(s);
        if let Some(screen) = self.screen.borrow_mut().as_mut() {
            screen.draw(&frame);
        }
    }

    // Menu and quick adjust

    fn show_panels(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let entry = |name: &str, note: &str, section, gap| MenuEntry { name: name.into(), note: note.into(), section, gap };
        ui.set_menu(model(vec![
            entry("Open files…", "Ctrl O", false, false),
            entry("Open folder…", "F2", false, true),
            entry("VR picture", "›", true, false),
            entry("VR view", "›", true, false),
            entry("3D source", "›", true, false),
            entry("3D output", "›", true, true),
            entry("Picture shape", "›", true, false),
            entry("Sound", "›", true, false),
            entry("Subtitles", "›", true, false),
            entry("Chapters", "›", true, false),
            entry("Speed", "›", true, true),
            entry("Repeat a section", "B", false, false),
            entry("Save this frame", "Ctrl E", false, false),
            entry("Quick adjust", "F7", false, false),
            entry("Full screen", "Enter", false, true),
            entry("Quit", "Ctrl Q", false, false),
        ]));
        let section = self.state.borrow().section.clone();
        ui.set_section(section.as_str().into());
        ui.set_choices(model(self.choices(&section).into_iter().map(|c| Choice { name: c.0.into(), note: c.1.into(), on: c.2 }).collect()));
        let tab = self.state.borrow().tab;
        ui.set_tabs(model(TABS.iter().map(|t| (*t).into()).collect()));
        ui.set_tab(tab as i32);
        ui.set_bands(tab == 1);
        let knobs: Vec<Knob> = self.knobs(tab).into_iter().map(|(name, min, max, value, unit)| Knob { name: name.into(), text: format!("{}{unit}", (value * 100.0).round() / 100.0).into(), min, max, value }).collect();
        // Update in place so a drag is not interrupted.
        let old = ui.get_knobs();
        if old.row_count() == knobs.len() {
            for (i, k) in knobs.into_iter().enumerate() {
                old.set_row_data(i, k);
            }
        } else {
            ui.set_knobs(model(knobs));
        }
    }

    fn tracks(&self, kind: &str) -> Vec<(String, String, bool, String)> {
        let count = self.player.number("track-list/count").unwrap_or(0.0) as usize;
        let get = |i: usize, key: &str| self.player.get(&format!("track-list/{i}/{key}"));
        (0..count)
            .filter(|i| get(*i, "type").as_deref() == Some(kind))
            .map(|i| {
                let id = get(i, "id").unwrap_or_default();
                let name = get(i, "title").or_else(|| get(i, "lang")).unwrap_or_else(|| format!("Track {id}"));
                (name, get(i, "codec").unwrap_or_default(), get(i, "selected").as_deref() == Some("yes"), id)
            })
            .collect()
    }

    fn choices(&self, section: &str) -> Vec<(String, String, bool)> {
        let s = self.state.borrow();
        let plain = |name: &str, on| (name.to_string(), String::new(), on);
        match section {
            "VR picture" => projections().into_iter().map(|(n, p)| plain(n, p == s.vr.projection)).collect(),
            "VR view" => vec![
                plain("Normal", s.vr.lens == Lens::Normal),
                plain("Little planet", s.vr.lens == Lens::LittlePlanet),
                plain("Four cameras", s.vr.lens == Lens::FourCameras),
                plain("Repeat 180° behind you", s.vr.wrap_180),
                plain("Look straight ahead", false),
            ],
            "3D source" => vec![
                plain("Not 3D", s.vr.layout == Layout::Mono),
                plain("Side by side", s.vr.layout == Layout::SideBySide),
                plain("Top and bottom", s.vr.layout == Layout::TopBottom),
                plain("Swap left and right", s.vr.swap_eyes),
                plain("Mirror each eye", s.vr.mirror),
                plain("Each eye has its full size", s.full_eyes == Some(true)),
            ],
            "3D output" => outputs().into_iter().map(|(n, o)| plain(&n, o == s.vr.output)).collect(),
            "Picture shape" => {
                let now = self.player.number("video-aspect-override").unwrap_or(-1.0);
                [("As recorded", -1.0), ("4:3", 4.0 / 3.0), ("16:9", 16.0 / 9.0), ("16:10", 1.6), ("1.85:1", 1.85), ("2.35:1", 2.35)].map(|(n, a)| plain(n, (now - a).abs() < 0.01 || (a < 0.0 && now <= 0.0))).into()
            }
            "Sound" => self.tracks("audio").into_iter().map(|t| (t.0, t.1, t.2)).collect(),
            "Subtitles" => {
                let list = self.tracks("sub");
                let none = !list.iter().any(|t| t.2);
                std::iter::once(plain("Off", none)).chain(list.into_iter().map(|t| (t.0, t.1, t.2))).chain([plain("Load a file…", false)]).collect()
            }
            "Chapters" => {
                let now = self.player.number("chapter").unwrap_or(-1.0) as i64;
                (0..self.player.number("chapter-list/count").unwrap_or(0.0) as i64)
                    .map(|i| {
                        let title = self.player.get(&format!("chapter-list/{i}/title")).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Chapter {}", i + 1));
                        (title, clock(self.player.number(&format!("chapter-list/{i}/time")).unwrap_or(0.0)), i == now)
                    })
                    .collect()
            }
            "Speed" => {
                let now = self.player.number("speed").unwrap_or(1.0);
                [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0].map(|v| plain(&format!("{v}×"), (now - v).abs() < 0.01)).into()
            }
            _ => Vec::new(),
        }
    }

    fn choose(self: &Rc<Self>, i: usize) {
        let section = self.state.borrow().section.clone();
        let mut close = true;
        {
            let mut s = self.state.borrow_mut();
            match section.as_str() {
                "VR picture" => s.vr.projection = projections()[i].1,
                "VR view" => match i {
                    0 => s.vr.lens = Lens::Normal,
                    1 => s.vr.lens = Lens::LittlePlanet,
                    2 => s.vr.lens = Lens::FourCameras,
                    3 => s.vr.wrap_180 = !s.vr.wrap_180,
                    _ => s.vr.camera = Camera::default(),
                },
                "3D source" => match i {
                    0 => s.vr.layout = Layout::Mono,
                    1 => s.vr.layout = Layout::SideBySide,
                    2 => s.vr.layout = Layout::TopBottom,
                    3 => s.vr.swap_eyes = !s.vr.swap_eyes,
                    4 => s.vr.mirror = !s.vr.mirror,
                    _ => s.full_eyes = if s.full_eyes == Some(true) { None } else { Some(true) },
                },
                "3D output" => s.vr.output = outputs()[i].1,
                _ => close = false,
            }
        }
        if close {
            self.vr_changed();
            return;
        }
        match section.as_str() {
            "Picture shape" => self.set("video-aspect-override", ["-1", "4:3", "16:9", "16:10", "1.85", "2.35"][i]),
            "Sound" => self.set("aid", &self.tracks("audio")[i].3),
            "Subtitles" if i == 0 => self.set("sid", "no"),
            "Subtitles" => match self.tracks("sub").get(i - 1) {
                Some(t) => self.set("sid", &t.3),
                None => self.pick_files("Load subtitles", false, |app, files| files.iter().for_each(|f| app.run(&["sub-add", f]))),
            },
            "Chapters" => self.set("chapter", &i.to_string()),
            "Speed" => self.set("speed", &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0][i].to_string()),
            _ => {}
        }
        self.show_panels();
    }

    fn knobs(&self, tab: usize) -> Vec<(&'static str, f32, f32, f32, &'static str)> {
        let n = |name: &str, or: f64| self.player.number(name).unwrap_or(or) as f32;
        let s = self.state.borrow();
        match tab {
            0 => vec![
                ("Brightness", -100.0, 100.0, n("brightness", 0.0), ""),
                ("Contrast", -100.0, 100.0, n("contrast", 0.0), ""),
                ("Color", -100.0, 100.0, n("saturation", 0.0), ""),
                ("Hue", -100.0, 100.0, n("hue", 0.0), ""),
                ("Gamma", -100.0, 100.0, n("gamma", 0.0), ""),
            ],
            1 => BANDS.iter().zip(s.eq).map(|((name, _), v)| (*name, -12.0, 12.0, v, "")).collect(),
            2 => vec![
                ("Size", 0.5, 2.0, n("sub-scale", 1.0), "×"),
                ("Height", 0.0, 100.0, 100.0 - n("sub-pos", 100.0), "%"),
                ("Delay", -5.0, 5.0, n("sub-delay", 0.0), " s"),
                ("3D depth", -10.0, 10.0, s.subtitle_depth, ""),
            ],
            3 => vec![("Speed", 0.25, 4.0, n("speed", 1.0), "×"), ("Sound delay", -2.0, 2.0, n("audio-delay", 0.0), " s")],
            _ => vec![
                ("View angle", 30.0, 150.0, s.vr.camera.fov, "°"),
                ("Look left or right", -180.0, 180.0, s.vr.camera.yaw, "°"),
                ("Look up or down", -90.0, 90.0, s.vr.camera.pitch, "°"),
                ("Tilt", -180.0, 180.0, s.vr.camera.roll, "°"),
                ("Depth (move right eye)", -10.0, 10.0, s.vr.right_shift[0] * 100.0, "%"),
                ("Right eye height", -10.0, 10.0, s.vr.right_shift[1] * 100.0, "%"),
            ],
        }
    }

    fn turn_knob(&self, i: usize, v: f32) {
        let tab = self.state.borrow().tab;
        match tab {
            0 => self.set(["brightness", "contrast", "saturation", "hue", "gamma"][i], &(v.round() as i32).to_string()),
            1 => {
                self.state.borrow_mut().eq[i] = v.round();
                self.apply_eq();
            }
            2 if i == 3 => {
                self.state.borrow_mut().subtitle_depth = v;
                self.vr_changed();
            }
            2 => self.set(["sub-scale", "sub-pos", "sub-delay"][i], &if i == 1 { 100.0 - v.round() } else { v }.to_string()),
            3 => self.set(["speed", "audio-delay"][i], &format!("{v:.2}")),
            _ => {
                {
                    let vr = &mut self.state.borrow_mut().vr;
                    match i {
                        0 => vr.camera.fov = v,
                        1 => vr.camera.yaw = v,
                        2 => vr.camera.pitch = v,
                        3 => vr.camera.roll = v,
                        _ => vr.right_shift[i - 4] = v / 100.0,
                    }
                }
                self.vr_changed();
            }
        }
        self.show_panels();
    }

    fn apply_eq(&self) {
        let eq = self.state.borrow().eq;
        let chain: Vec<String> = BANDS.iter().zip(eq).filter(|(_, g)| *g != 0.0).map(|((_, f), g)| format!("equalizer=f={f}:t=o:w=1:g={g}")).collect();
        self.set("af", &if chain.is_empty() { String::new() } else { format!("lavfi=[{}]", chain.join(",")) });
    }

    fn reset_tab(&self) {
        let tab = self.state.borrow().tab;
        match tab {
            0 => ["brightness", "contrast", "saturation", "hue", "gamma"].iter().for_each(|k| self.set(k, "0")),
            1 => {
                self.state.borrow_mut().eq = [0.0; 10];
                self.apply_eq();
            }
            2 => {
                [("sub-scale", "1"), ("sub-pos", "100"), ("sub-delay", "0")].iter().for_each(|(k, v)| self.set(k, v));
                self.state.borrow_mut().subtitle_depth = 0.0;
            }
            3 => [("speed", "1"), ("audio-delay", "0")].iter().for_each(|(k, v)| self.set(k, v)),
            _ => {
                let mut s = self.state.borrow_mut();
                s.vr.camera = Camera::default();
                s.vr.right_shift = [0.0; 2];
            }
        }
        self.vr_changed();
    }

    // Input

    fn pick_files(&self, title: &'static str, folder: bool, then: fn(&Rc<App>, Vec<String>)) {
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title(title);
            let picked = if folder { dialog.pick_folder().map(|f| vec![f]) } else { dialog.pick_files() };
            let files: Vec<String> = picked.unwrap_or_default().iter().map(|p| p.to_string_lossy().into_owned()).collect();
            if !files.is_empty() {
                later(move |app| then(app, files));
            }
        });
    }

    fn action(self: &Rc<Self>, name: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut keep_menu = false;
        match name {
            "open" | "Open files…" => self.pick_files("Open files", false, |app, f| app.add(f, true)),
            "Open folder…" => self.pick_files("Open a folder", true, |app, f| app.add(f, true)),
            "add" => self.pick_files("Add to the playlist", false, |app, f| app.add(f, false)),
            "play" => {
                if self.player.flag("idle-active") {
                    let current = self.state.borrow().current.unwrap_or(0);
                    self.play(current);
                } else {
                    self.run(&["cycle", "pause"]);
                }
            }
            "stop" => self.run(&["stop"]),
            "previous" => self.step(-1),
            "next" => self.step(1),
            "mute" => self.run(&["cycle", "mute"]),
            "fullscreen" | "Full screen" => {
                let full = !ui.get_full();
                ui.set_full(full);
                ui.window().set_fullscreen(full);
            }
            "minimise" => ui.window().set_minimized(true),
            "maximise" => ui.window().set_maximized(!ui.window().is_maximized()),
            "quit" | "Quit" => {
                slint::quit_event_loop().ok();
            }
            "Repeat a section" => {
                self.run(&["ab-loop"]);
                let point = |n| self.player.number(n).map(clock);
                self.say(match (point("ab-loop-a"), point("ab-loop-b")) {
                    (Some(a), Some(b)) => format!("Repeating {a} to {b}"),
                    (Some(a), None) => format!("Repeat starts at {a}. Press again to set the end"),
                    _ => "Repeat off".into(),
                });
            }
            "Save this frame" => {
                self.run(&["screenshot", "video"]);
                self.say("Frame saved");
            }
            "Quick adjust" => ui.set_show_adjust(!ui.get_show_adjust()),
            "vr-panel" => {
                self.state.borrow_mut().tab = 4;
                ui.set_show_adjust(true);
                self.show_panels();
            }
            "reset-tab" => self.reset_tab(),
            section => {
                keep_menu = true;
                self.state.borrow_mut().section = section.into();
                self.show_panels();
            }
        }
        if !keep_menu {
            ui.set_show_menu(false);
        }
    }

    /// Test input: `move X Y`, `click X Y`, `key K`, `wait`, `menu`, `SECTION=N`, or an action name.
    /// Negative positions count from the right or bottom edge.
    fn scripted(self: &Rc<Self>, step: &str) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let Some(ui) = self.ui.upgrade() else { return };
        let words: Vec<&str> = step.split(' ').collect();
        let place = || {
            let size = ui.window().size().to_logical(ui.window().scale_factor());
            let n = |i: usize, full: f32| words.get(i).and_then(|w| w.parse::<f32>().ok()).map_or(0.0, |v| if v < 0.0 { full + v } else { v });
            slint::LogicalPosition::new(n(1, size.width), n(2, size.height))
        };
        match words[0] {
            "move" => ui.window().dispatch_event(WindowEvent::PointerMoved { position: place() }),
            "click" => {
                let (position, button) = (place(), PointerEventButton::Left);
                ui.window().dispatch_event(WindowEvent::PointerMoved { position });
                ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
                ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            }
            "key" => {
                let text: SharedString = words.get(1).copied().unwrap_or(" ").into();
                ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                ui.window().dispatch_event(WindowEvent::KeyReleased { text });
            }
            "wait" => {}
            "menu" => ui.set_show_menu(true),
            _ => match step.split_once('=') {
                Some((section, i)) => {
                    self.state.borrow_mut().section = section.into();
                    self.choose(i.parse().unwrap_or(0));
                }
                None => self.action(step),
            },
        }
    }

    fn look(&self, yaw: f32, pitch: f32) {
        self.state.borrow_mut().vr.camera.turn(yaw, pitch);
        self.vr_changed();
    }

    fn key(self: &Rc<Self>, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        use slint::platform::Key;
        let is = |k: Key| text == SharedString::from(k).as_str();
        let vr = self.state.borrow().vr;
        let Some(ui) = self.ui.upgrade() else { return false };
        let arrow = [(Key::LeftArrow, -1.0, 0.0), (Key::RightArrow, 1.0, 0.0), (Key::UpArrow, 0.0, 1.0), (Key::DownArrow, 0.0, -1.0)].into_iter().find(|a| is(a.0));
        if let Some((_, x, y)) = arrow {
            if alt && vr.projection.is_vr() {
                self.look(x * 5.0, y * 5.0);
            } else if x != 0.0 {
                let step = if ctrl { 30.0 } else if shift { 60.0 } else { 5.0 };
                self.run(&["seek", &(x * step).to_string(), if ctrl || shift { "relative" } else { "relative+exact" }]);
            } else {
                self.run(&["add", "volume", &(y * 5.0).to_string()]);
                self.say(format!("Volume {}%", self.player.number("volume").unwrap_or(0.0)));
            }
            return true;
        }
        if is(Key::Escape) {
            if ui.get_show_menu() { ui.set_show_menu(false) } else if ui.get_full() { self.action("fullscreen") } else { ui.set_show_adjust(false) }
        } else if is(Key::Return) {
            self.action("fullscreen");
        } else if is(Key::PageUp) {
            self.action("previous");
        } else if is(Key::PageDown) {
            self.action("next");
        } else if is(Key::F2) {
            self.action("Open folder…");
        } else if is(Key::F3) {
            self.action("open");
        } else if is(Key::F6) {
            ui.set_show_list(!ui.get_show_list());
        } else if is(Key::F7) {
            self.action("Quick adjust");
        } else {
            match (text.to_lowercase().as_str(), ctrl) {
                (" ", _) => self.action("play"),
                ("o", true) => self.action("open"),
                ("e", true) => self.action("Save this frame"),
                ("q", true) => self.action("quit"),
                ("m", false) => self.action("mute"),
                ("b", false) => self.action("Repeat a section"),
                ("f", false) => self.run(&["frame-step"]),
                ("d", false) => self.run(&["frame-back-step"]),
                ("x", false) => self.run(&["add", "speed", "-0.1"]),
                ("c", false) => self.run(&["add", "speed", "0.1"]),
                ("z", false) => self.set("speed", "1"),
                ("j", false) => {
                    // Step through the usual 3D sources.
                    let next = match vr.layout {
                        Layout::Mono => Layout::SideBySide,
                        Layout::SideBySide => Layout::TopBottom,
                        Layout::TopBottom => Layout::Mono,
                    };
                    self.state.borrow_mut().vr.layout = next;
                    self.vr_changed();
                    self.say(match next {
                        Layout::Mono => "3D off",
                        Layout::SideBySide => "3D: side by side",
                        Layout::TopBottom => "3D: top and bottom",
                    });
                }
                ("v", false) => {
                    let all = projections();
                    let at = all.iter().position(|p| p.1 == vr.projection).unwrap_or(0);
                    let (name, next) = all[(at + 1) % all.len()];
                    self.state.borrow_mut().vr.projection = next;
                    self.vr_changed();
                    self.say(format!("VR picture: {name}"));
                }
                _ => return false,
            }
        }
        true
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut files = Vec::new();
    let (mut shot_path, mut script, mut mpv_options) = (None, Vec::new(), Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" => {
                println!("TopPlayer {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" => {
                println!("Usage: topplayer [files, folders or links]\n\n  --mpv NAME=VALUE  change an mpv setting\n\nTesting:\n  --shot FILE.ppm   save the window after two seconds and quit\n  --do ACTION       run a menu action first, or SECTION=NUMBER to pick a choice");
                return Ok(());
            }
            "--shot" => shot_path = args.next().map(PathBuf::from),
            "--do" => script.extend(args.next()),
            "--mpv" => mpv_options.extend(args.next()),
            _ => files.push(arg),
        }
    }

    // OpenGL ES corrupts GPU-decoded frames on NVIDIA (seen with 620.85), so it is only a fallback
    // for devices without desktop OpenGL.
    let backend = slint::BackendSelector::new().backend_name("winit".into()).renderer_name("femtovg".into());
    if std::env::var_os("TOPPLAYER_GLES").is_some() { backend.require_opengl_es() } else { backend.require_opengl() }.select()?;
    let ui = Main::new()?;
    let pictures = std::env::var("HOME").map(|h| h + "/Pictures/TopPlayer").unwrap_or_else(|_| ".".into());
    let player = Player::new(&[
        ("vo", "libmpv"),
        ("hwdec", "auto-safe"),
        ("config", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("keep-open", "yes"),
        ("idle", "yes"),
        ("volume-max", "150"),
        ("sub-auto", "fuzzy"),
        // Show a subtitle track even when the file does not mark one as default.
        ("subs-fallback", "yes"),
        ("audio-client-name", "TopPlayer"),
        ("screenshot-directory", &pictures),
        ("screenshot-template", "%F %wH.%wM.%wS.%wT"),
    ])?;
    if shot_path.is_some() {
        // Tests never make a sound.
        player.set("ao", "null")?;
    }
    for option in &mpv_options {
        let (name, value) = option.split_once('=').unwrap_or((option, "yes"));
        player.set(name, value)?;
    }
    for name in ["pause", "eof-reached", "duration", "volume", "mute", "track-list", "sub-text", "video-params", "idle-active"] {
        player.observe(name)?;
    }
    let app = Rc::new(App {
        ui: ui.as_weak(),
        player: player.clone(),
        state: RefCell::new(State { files: Vec::new(), current: None, filter: String::new(), vr: Settings::default(), full_eyes: None, subtitle_depth: 0.0, section: "VR picture".into(), tab: 0, eq: [0.0; 10], drag: None, notice_until: None, last_mouse: Instant::now(), preview: None }),
        screen: RefCell::new(None),
        thumbs: thumbs::start(|t, picture| later(move |app| app.show_preview(t, &picture))),
        shot: Cell::new(None),
        shot_path,
    });
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    player.on_wakeup(|| later(|app| app.events()));

    macro_rules! on {
        ($set:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
            let $a = app.clone();
            ui.$set(move |$($arg),*| $body);
        }};
    }
    on!(on_action, |a, name| a.action(&name));
    on!(on_seek, |a, t| a.run(&["seek", &t.to_string(), "absolute"]));
    on!(on_preview, |a, t| a.preview(t));
    on!(on_mouse_active, |a| {
        a.state.borrow_mut().last_mouse = Instant::now();
        if let Some(ui) = a.ui.upgrade() {
            ui.set_hide_cursor(false)
        }
    });
    on!(on_set_volume, |a, v| {
        a.set("mute", "no");
        a.set("volume", &v.round().to_string())
    });
    on!(on_play_item, |a, i| a.play(i as usize));
    on!(on_find, |a, text| {
        a.state.borrow_mut().filter = text.to_lowercase();
        a.show_list()
    });
    on!(on_choose, |a, i| a.choose(i as usize));
    on!(on_pick_tab, |a, i| {
        a.state.borrow_mut().tab = i as usize;
        a.show_panels()
    });
    on!(on_turn_knob, |a, i, v| a.turn_knob(i as usize, v));
    on!(on_look_start, |a, x, y| a.state.borrow_mut().drag = Some((x, y, 0.0)));
    on!(on_look_move, |a, x, y| {
        let width = a.ui.upgrade().map_or(1.0, |ui| ui.get_video_w());
        {
            let mut s = a.state.borrow_mut();
            let Some((px, py, far)) = s.drag else { return };
            s.drag = Some((x, y, far + (x - px).abs() + (y - py).abs()));
            if !s.vr.projection.is_vr() {
                return;
            }
            s.vr.camera.drag(x - px, y - py, width);
        }
        a.vr_changed()
    });
    on!(on_video_clicked, |a| {
        // A drag that looked around is not a click.
        let far = a.state.borrow_mut().drag.take().map_or(0.0, |d| d.2);
        if far < 6.0 {
            a.action("play")
        }
    });
    on!(on_wheel, |a, delta, ctrl| {
        let vr = a.state.borrow().vr.projection.is_vr();
        if vr != ctrl {
            a.state.borrow_mut().vr.camera.zoom(if delta > 0.0 { 0.93 } else { 1.075 });
            a.vr_changed();
        } else {
            a.run(&["add", "volume", if delta > 0.0 { "5" } else { "-5" }]);
            a.say(format!("Volume {}%", a.player.number("volume").unwrap_or(0.0)));
        }
    });
    {
        let a = app.clone();
        ui.on_key(move |text, ctrl, shift, alt| a.key(&text, ctrl, shift, alt));
    }

    let a = app.clone();
    ui.window().set_rendering_notifier(move |state, api| match state {
        slint::RenderingState::RenderingSetup => {
            let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api else { return };
            let redraw = || later(|app| if let Some(ui) = app.ui.upgrade() { ui.window().request_redraw() });
            match unsafe { video::Screen::new(&a.player, *get_proc_address, redraw) } {
                Ok(screen) => {
                    *a.screen.borrow_mut() = Some(screen);
                    later(|app| {
                        let files = std::mem::take(&mut app.state.borrow_mut().files);
                        if !files.is_empty() {
                            app.add(files, true);
                        }
                    });
                }
                Err(e) => eprintln!("Could not start video output: {e}"),
            }
        }
        slint::RenderingState::BeforeRendering => a.draw(),
        slint::RenderingState::AfterRendering => {
            if let Some(screen) = a.screen.borrow().as_ref() {
                screen.swapped();
                if a.shot.get().is_some_and(|t| t < Instant::now()) && let (Some(ui), Some(path)) = (a.ui.upgrade(), &a.shot_path) {
                    a.shot.set(None);
                    let size = ui.window().size();
                    let mut data = format!("P6\n{} {}\n255\n", size.width, size.height).into_bytes();
                    data.extend(screen.grab(size.width as i32, size.height as i32));
                    std::fs::write(path, data).expect("window picture");
                    slint::quit_event_loop().ok();
                }
            }
        }
        slint::RenderingState::RenderingTeardown => {
            a.screen.borrow_mut().take();
        }
        _ => {}
    })?;

    app.state.borrow_mut().files = files;
    app.show_panels();
    let timer = slint::Timer::default();
    let a = app.clone();
    let started = Instant::now();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(200), move || {
        a.refresh();
        if a.shot_path.is_some() {
            // One scripted step per tick, so the window settles in between like with a real person.
            if started.elapsed() > Duration::from_millis(1200) && !script.is_empty() {
                a.scripted(&script.remove(0));
                if script.is_empty() {
                    a.shot.set(Some(Instant::now() + Duration::from_millis(900)));
                }
            } else if script.is_empty() && a.shot.get().is_none() && started.elapsed() < Duration::from_millis(1600) {
                a.shot.set(Some(Instant::now() + Duration::from_millis(1300)));
            }
            a.ui.unwrap().window().request_redraw();
        }
    });
    ui.invoke_focus_keys();
    ui.run()?;
    APP.with(|a| a.borrow_mut().take());
    Ok(())
}
