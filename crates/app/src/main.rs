// No console window on Windows. See system::console.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod actions;
mod address;
mod desktop;
#[cfg(target_os = "linux")]
mod drop;
mod export;
mod eyes;
#[cfg_attr(not(target_os = "linux"), path = "hdr_none.rs")]
mod hdr;
mod history;
#[cfg(target_os = "linux")]
mod icon;
mod info;
mod lang;
mod library;
mod lists;
#[macro_use]
mod look;
#[cfg(target_os = "macos")]
mod mac;
mod menu;
#[cfg_attr(target_os = "linux", path = "mpris.rs")]
mod media;
mod online;
mod options;
mod pad;
mod stereo;
mod subs;
mod subtools;
mod system;
mod thumbs;
mod tools;
mod update;
mod video;

use lang::{tr, trf};
use slint::winit_030::WinitWindowAccessor;
#[cfg(target_os = "linux")]
use slint::winit_030::winit;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use topplayer_core::{Event, Player};
use topplayer_vr::{AnaglyphColors, AnaglyphStyle, Camera, Layout, Lens, Output, Projection, Settings, from_name};

slint::include_modules!();

type Knobs = Vec<(&'static str, f32, f32, f32, &'static str)>;
const TABS: [&str; 5] = ["Picture", "Sound", "Subtitles", "Playback", "VR and 3D"];
const BANDS: [(&str, u32); 10] = [("31", 31), ("62", 62), ("125", 125), ("250", 250), ("500", 500), ("1k", 1000), ("2k", 2000), ("4k", 4000), ("8k", 8000), ("16k", 16000)];

/// What the small text box is asking for.
#[derive(Clone)]
enum Ask {
    Time,
    Link,
    Folder,
    NewList,
    RenameList,
    Profile,
    /// When to record this address, with its name.
    Record(String, String),
}

struct State {
    lists: lists::Lists,
    /// The playlist entry whose menu is open.
    item: Option<usize>,
    /// Decode on the processor for now, whatever the setting says.
    soft: bool,
    /// The format found in the name or the file itself.
    guess: topplayer_vr::Detected,
    /// Set while both eyes of a layered file play through our own stream.
    eyes: Option<eyes::Film>,
    both_as: topplayer_vr::Detected,
    /// mpv draws the subtitles once per eye.
    per_eye: bool,
    /// Files from the command line, opened once the window can draw.
    waiting: Vec<String>,
    store: options::Store,
    history: history::History,
    page: usize,
    search: String,
    recording: String,
    played: Vec<usize>,
    /// Set while a sleep or shut down countdown runs.
    power: Option<(Instant, &'static str)>,
    playing_file: String,
    /// What mpv was asked to open, until it was tried a second time.
    loading: String,
    show_facts: bool,
    prompt: Ask,
    awake: Option<system::Awake>,
    filter: String,
    vr: Settings,
    full_eyes: Option<bool>,
    subtitle_depth: f32,
    section: String,
    tab: usize,
    eq: [f32; 10],
    drag: Option<(f32, f32, f32)>,
    burst: bool,
    subtitles_hidden: bool,
    notice_until: Option<Instant>,
    /// When the pointer last moved, and where to, in pixels of the window.
    last_mouse: Instant,
    mouse_at: (f64, f64),
    /// The pointer is hidden, along with the bars that came in over the picture.
    away: bool,
    /// Where the pointer is, as parts of the picture area.
    pointed: (f32, f32),
    preview: Option<f64>,
}

struct App {
    ui: slint::Weak<Main>,
    prefs: Preferences,
    subtools: Subtitles,
    editor: RefCell<subtools::Editor>,
    second: RefCell<Option<desktop::Second>>,
    desktop: Option<std::sync::mpsc::Sender<media::Now>>,
    told: RefCell<media::Now>,
    config: PathBuf,
    data: PathBuf,
    player: Player,
    state: RefCell<State>,
    screen: RefCell<Option<video::Screen>>,
    thumbs: std::sync::mpsc::Sender<thumbs::Ask>,
    /// The position of the picture above the seek bar.
    preview_shown: Cell<f64>,
    shot: Cell<Option<Instant>>,
    shot_path: Option<PathBuf>,
    /// The brightness limit in nits while the picture goes out as HDR.
    hdr_peak: Cell<Option<u32>>,
    /// The frames are too big to measure their brightness.
    huge: Cell<bool>,
    update: RefCell<update::Update>,
    /// The user was told that HDR does not work here.
    hdr_refused: Cell<bool>,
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

/// Good enough for shuffling a playlist.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

/// The picture controls, by mpv name.
const PICTURE: [&str; 5] = ["brightness", "contrast", "saturation", "hue", "gamma"];

fn title_of(file: &str) -> String {
    if let Some((scheme, rest)) = file.split_once("://") {
        if let Some(disc) = [("dvd", "DVD"), ("bd", "Blu-ray"), ("cdda", "Audio CD")].iter().find(|d| d.0 == scheme) {
            let folder = rest.split_once('/').and_then(|r| Path::new(r.1).file_name());
            return folder.map_or_else(|| tr(disc.1), |f| f.to_string_lossy().into_owned());
        }
        // Never show a password that is part of an address.
        let host = rest.split('/').next().unwrap_or("");
        return host.rfind('@').map_or_else(|| file.to_string(), |i| format!("{scheme}://{}", &rest[i + 1..]));
    }
    Path::new(file).file_stem().map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned())
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// Leaves a list alone when nothing in it changed, so the entry under the pointer stays the same one.
fn replace<T: Clone + PartialEq + 'static>(old: ModelRc<T>, new: Vec<T>, set: impl Fn(ModelRc<T>)) {
    if old.row_count() != new.len() || old.iter().zip(&new).any(|(a, b)| a != *b) {
        set(model(new));
    }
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
            out.push((format!("{}, {}", tr(name), tr(kind)), Output::Anaglyph(colors, style)));
        }
    }
    out.push((format!("{}, {}", tr("Red/blue"), tr("gray")), Output::Anaglyph(RedBlue, Gray)));
    out.push((format!("{}, {}", tr("Red/green"), tr("gray")), Output::Anaglyph(RedGreen, Gray)));
    out
}

impl App {
    fn say(&self, text: impl Into<SharedString>) {
        if let Some(ui) = self.ui.upgrade() {
            let text = tr(&text.into() as &SharedString);
            // Long messages, such as file names, stay longer.
            let time = 1500 + 40 * text.len().saturating_sub(20) as u64;
            ui.set_notice(text.into());
            self.state.borrow_mut().notice_until = Some(Instant::now() + Duration::from_millis(time));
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

    // Settings

    pub fn opt(&self, key: &str) -> String {
        self.state.borrow().store.get(key)
    }

    fn on(&self, key: &str) -> bool {
        self.opt(key) == "yes"
    }

    fn set_opt(&self, key: &str, value: &str) {
        self.state.borrow_mut().store.set(key, value);
        self.apply(key);
        self.show_panels();
        self.show_prefs();
    }

    fn toggle(&self, key: &str) -> bool {
        let on = !self.on(key);
        self.set_opt(key, if on { "yes" } else { "no" });
        on
    }

    /// Put one setting into effect.
    fn apply(&self, key: &str) {
        let value = self.opt(key);
        if key == "mpv.keepaspect" {
            self.vr_changed();
        } else if key == "headset-screen" {
            self.feed_headset();
        } else if let Some(name) = key.strip_prefix("mpv.") {
            // Leave the decoder on its copy mode while filters need frames in memory.
            if name == "hwdec" {
                self.apply_filters();
            } else if name == "hdr-compute-peak" && value == "auto" && self.huge.get() {
                self.set(name, "no");
            } else if name != "target-prim" || self.hdr_peak.get().is_none() {
                self.set(name, &value);
            }
        } else if key.starts_with("vf.") {
            if key == "vf.script" && !value.is_empty() && !Path::new(&value).is_file() {
                self.say(trf("There is no file {}", &[&value]));
            } else if cfg!(whole) && key == "vf.script" && !value.is_empty() {
                self.say(tr("VapourSynth scripts need TopPlayer from a package, not the single file"));
            }
            self.apply_filters();
        } else if key.starts_with("af.") {
            self.apply_eq();
        } else {
            match key {
                "eq-preset" => {
                    if let Some((_, gains)) = options::EQ.iter().find(|p| p.0 == value) {
                        self.state.borrow_mut().eq = *gains;
                        self.apply_eq();
                    }
                }
                "shaders" => self.set("glsl-shaders", &value),
                "pictures" => {
                    let folder = if value.is_empty() { system::home().join("Pictures").join("TopPlayer").to_string_lossy().into_owned() } else { value };
                    self.set("screenshot-directory", &folder);
                }
                "shuffle" | "repeat" => {
                    self.state.borrow_mut().played.clear();
                    if let Some(ui) = self.ui.upgrade() {
                        ui.set_shuffled(self.on("shuffle"));
                        ui.set_repeating(self.opt("repeat") != "off");
                    }
                }
                "chapter-marks" => self.show_marks(),
                "theme" | "accent" => {
                    let theme = look::THEMES.iter().find(|t| t.0 == self.opt("theme")).map_or(&look::THEMES[0].1, |t| &t.1);
                    let accent = look::ACCENTS.iter().find(|a| a.0 == self.opt("accent")).map_or(look::ACCENTS[0].1, |a| a.1);
                    if let Some(ui) = self.ui.upgrade() {
                        paint!(theme, accent, ui, self.prefs, self.subtools);
                    }
                }
                "language" => {
                    lang::load(&value, &self.config.join("lang"));
                    if let Some(ui) = self.ui.upgrade() {
                        let turn = ui.global::<Words>().get_turn() + 1;
                        ui.global::<Words>().set_turn(turn);
                        self.prefs.global::<Words>().set_turn(turn);
                        self.subtools.global::<Words>().set_turn(turn);
                    }
                    self.show_list();
                    self.show_update();
                }
                "on-top" => self.set_on_top(value == "yes"),
                "compact" => {
                    if let Some(ui) = self.ui.upgrade() {
                        ui.set_bare(value == "yes");
                    }
                }
                "opacity" | "hdr" | "hdr-peak" => {
                    if let Some(ui) = self.ui.upgrade() {
                        ui.window().request_redraw();
                    }
                }
                "visual" => self.show_visual(),
                "second-output" => self.follow(),
                _ => {}
            }
        }
    }

    fn apply_filters(&self) {
        let (chain, decoder) = {
            let s = self.state.borrow();
            (s.store.video_filters(), s.store.get("mpv.hwdec"))
        };
        let copy = match decoder.as_str() {
            _ if self.state.borrow().soft => "no".into(),
            _ if chain.is_empty() => decoder.clone(),
            "auto-safe" => "auto-copy-safe".into(),
            d if d == "no" || d.ends_with("-copy") => d.into(),
            d => format!("{d}-copy"),
        };
        self.set("hwdec", &copy);
        let (per_eye, layout) = {
            let s = self.state.borrow();
            (s.per_eye, s.vr.layout)
        };
        let eyes = if per_eye {
            let (w, h) = self.source();
            let (mode, cell) = if layout == Layout::SideBySide { ("sbs2l", w as f32 / 2.0 / h as f32) } else { ("ab2l", w as f32 * 2.0 / h as f32) };
            // Half-width eyes are stretched later. The pixel shape makes mpv draw its text narrow to match.
            self.set("sub-ass-video-aspect-override", &(cell / self.eye_aspect()).clamp(0.1, 10.0).to_string());
            format!("format=stereo-in={mode}")
        } else {
            self.set("sub-ass-video-aspect-override", "0");
            String::new()
        };
        let colors = self.state.borrow().eyes.as_ref().map_or("", |f| f.colors);
        self.set("vf", &[colors, chain.as_str(), &eyes].into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(","));
    }

    fn show_prefs(&self) {
        let s = self.state.borrow();
        let mut pages: Vec<&str> = Vec::new();
        for o in options::OPTIONS {
            if pages.last() != Some(&o.page) {
                pages.push(o.page);
            }
        }
        pages.extend(["Keys", "About"]);
        let page = pages[s.page.min(pages.len() - 1)];
        let find = s.search.to_lowercase();
        self.prefs.set_about(page == "About" && find.is_empty());
        self.prefs.set_updates(page == "Updates" && find.is_empty());
        let blank = Pref { key: "".into(), name: "".into(), help: "".into(), kind: 0, on: false, text: "".into(), number: 0.0, min: 0.0, max: 1.0, picks: ModelRc::default(), picked: -1 };
        let mut rows: Vec<Pref> = options::OPTIONS
            .iter()
            .filter(|o| if find.is_empty() { o.page == page } else { format!("{} {} {}", tr(o.page), tr(o.name), tr(o.help)).to_lowercase().contains(&find) })
            .map(|o| {
                let value = s.store.get(o.key);
                let mut row = Pref { key: o.key.into(), name: tr(o.name).into(), help: tr(o.help).into(), text: value.as_str().into(), ..blank.clone() };
                match &o.kind {
                    options::Kind::Switch => row.on = value == "yes",
                    options::Kind::Pick(list) => {
                        row.kind = 1;
                        row.picks = model(list.iter().map(|p| tr(p.0).into()).collect());
                        row.picked = list.iter().position(|p| p.1 == value).map_or(-1, |i| i as i32);
                        row.text = list.iter().find(|p| p.1 == value).map_or(value.clone(), |p| tr(p.0)).into();
                    }
                    options::Kind::Range(min, max, _, unit) => {
                        (row.kind, row.min, row.max, row.number) = (2, *min, *max, value.parse().unwrap_or(0.0));
                        row.text = format!("{}{unit}", (row.number * 100.0).round() / 100.0).into();
                    }
                    options::Kind::Text => row.kind = 3,
                }
                row
            })
            .collect();
        if page == "Keys" || !find.is_empty() {
            rows.extend(actions::ACTIONS.iter().filter(|a| find.is_empty() || tr(a.1).to_lowercase().contains(&find)).map(|(id, label, _)| Pref { key: (*id).into(), name: tr(label).into(), kind: 4, text: s.keys_of(id).replace(' ', "  /  ").into(), ..blank.clone() }));
        }
        let names: Vec<SharedString> = pages.iter().map(|p| tr(p).into()).collect();
        if !self.prefs.get_pages().iter().eq(names.iter().cloned()) {
            self.prefs.set_pages(model(names));
        }
        self.prefs.set_page(s.page.min(pages.len() - 1) as i32);
        self.prefs.set_recording(s.recording.as_str().into());
        // Update in place while a slider moves, so the drag goes on.
        let old = self.prefs.get_rows();
        if old.row_count() == rows.len() && old.iter().zip(&rows).all(|(a, b)| a.key == b.key) {
            rows.into_iter().enumerate().for_each(|(i, r)| old.set_row_data(i, r));
        } else {
            self.prefs.set_rows(model(rows));
        }
    }

    fn events(&self) {
        for event in self.player.events() {
            match event {
                Event::FileLoaded => self.loaded(),
                Event::EndFile(Some(error)) if self.load_anyway(&error) => {}
                Event::EndFile(Some(error)) => self.say(trf("Could not play this file: {}", &[&error])),
                Event::Changed(name) if name == "eof-reached" && self.player.flag("eof-reached") => self.finished(),
                Event::Shutdown => {
                    slint::quit_event_loop().ok();
                }
                _ => {}
            }
        }
        self.refresh();
    }

    /// The file or address that plays, also while its two eyes come through our own stream.
    pub fn playing_path(&self) -> String {
        let path = self.player.get("path").unwrap_or_default();
        path.strip_prefix(eyes::SCHEME).and_then(|p| p.strip_prefix("://")).map_or(path.clone(), Into::into)
    }

    fn loaded(&self) {
        let path = self.playing_path();
        let both = self.player.get("path").is_some_and(|p| p != path);
        if !both {
            self.state.borrow_mut().eyes = None;
        }
        let size = self.source();
        let detect = self.on("vr-detect");
        self.state.borrow_mut().guess = Default::default();
        let mut guess = if detect { from_name(&path, (size.0 > 0).then_some((size.0 as u32, size.1 as u32))) } else { Default::default() };
        if both {
            let was = self.state.borrow().both_as;
            guess = topplayer_vr::Detected { layout: Layout::SideBySide, swap_eyes: false, ..was };
        }
        let output = self.opt("vr-output").parse().ok().and_then(|i: usize| outputs().get(i).map(|o| o.1)).unwrap_or_default();
        let angle = self.opt("vr-angle").parse().unwrap_or(90.0);
        let resume = {
            let mut s = self.state.borrow_mut();
            s.vr.projection = guess.projection;
            s.vr.layout = guess.layout;
            s.vr.swap_eyes = guess.swap_eyes;
            s.vr.output = output;
            s.vr.camera = Camera { fov: angle, ..Default::default() };
            s.full_eyes = both.then_some(true);
            s.guess = guess;
            s.playing_file = path.clone();
            if s.store.get("history") == "yes" {
                s.history.played(&path);
                s.history.save();
            }
            (!both && s.store.get("resume") == "yes").then(|| s.history.positions.get(&path).copied()).flatten()
        };
        if let Some(t) = resume {
            self.run(&["seek", &t.to_string(), "absolute"]);
            self.say(trf("Continuing from {}", &[&clock(t)]));
        }
        if both {
            self.apply_filters();
        } else {
            self.read_format(path.clone());
        }
        self.learn();
        self.forget_edit_track();
        self.show_visual();
        self.vr_changed();
        if self.on("fit-window") {
            self.window_size(1.0);
        }
        self.thumbs.send(thumbs::Ask::Open(path)).ok();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_preview_image(slint::Image::default());
            ui.set_has_file(true);
        }
        self.show_marks();
    }

    /// Chapter and bookmark marks on the seek bar.
    fn show_marks(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let total = self.player.number("duration").unwrap_or(0.0);
        let count = if self.on("chapter-marks") { self.player.number("chapter-list/count").unwrap_or(0.0) as usize } else { 0 };
        let part = |t: f64| (total > 0.0).then_some((t / total) as f32);
        ui.set_chapters(model((1..count).filter_map(|i| self.player.number(&format!("chapter-list/{i}/time"))).filter_map(part).collect()));
        ui.set_marks(model(self.bookmarks().into_iter().filter_map(part).collect()));
    }

    fn bookmarks(&self) -> Vec<f64> {
        let s = self.state.borrow();
        s.history.bookmarks.get(&s.playing_file).cloned().unwrap_or_default()
    }

    /// Save where the current file is, before leaving it.
    fn remember(&self) {
        let (Some(at), Some(length)) = (self.player.number("time-pos"), self.player.number("duration")) else { return };
        let mut s = self.state.borrow_mut();
        if s.store.get("history") == "yes" && !s.playing_file.is_empty() {
            let file = s.playing_file.clone();
            s.history.stopped(&file, at, length);
            s.history.save();
        }
    }

    /// Hold off the screen lock while a video plays.
    fn stay_awake(&self, playing: bool) {
        let want = playing && self.shot_path.is_none() && self.on("stay-awake") && self.source().0 > 0;
        let mut s = self.state.borrow_mut();
        match (&s.awake, want) {
            (None, true) => s.awake = Some(system::Awake::new()),
            (Some(_), false) => s.awake = None,
            _ => {}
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
        let local = !self.playing_path().contains("://");
        if local && self.on("thumbnails") && self.source().0 > 0 {
            ui.set_preview_late((self.preview_shown.get() - t).abs() > 1.0);
            self.thumbs.send(thumbs::Ask::At(t)).ok();
        }
    }

    fn show_preview(&self, t: f64, picture: &thumbs::Picture) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = self.state.borrow();
        if s.preview.is_some() {
            // Thumbnails of a layered file only have its first eye.
            let layout = if s.eyes.is_some() { Layout::Mono } else { s.vr.layout };
            self.preview_shown.set(t);
            ui.set_preview_late(s.preview.is_some_and(|now| (now - t).abs() > 1.0));
            ui.set_preview_image(slint::Image::from_rgba8(thumbs::crop(picture, layout, s.vr.projection)));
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
        ui.set_time_text(if self.on("time-left") && total > 0.0 { format!("-{}", clock(total - time)) } else { clock(time) }.into());
        ui.set_duration_text(clock(total).into());
        let idle = p.flag("idle-active");
        let playing = !idle && !p.flag("pause");
        self.stay_awake(playing);
        self.check_timers();
        self.follow();
        self.tell_desktop(playing, idle, time, total);
        self.power();
        ui.set_facts(if self.state.borrow().show_facts { self.facts() } else { String::new() }.into());
        ui.set_playing(playing);
        ui.set_volume_max(p.number("volume-max").unwrap_or(150.0) as f32);
        ui.set_volume(p.number("volume").unwrap_or(100.0) as f32);
        ui.set_muted(p.flag("mute"));
        if idle {
            ui.set_has_file(false);
        }
        ui.set_file_title(if idle { String::new() } else { self.playing_title() }.into());
        self.show_badges();
        if ui.get_vr() && self.styled_subtitles() != self.state.borrow().per_eye && !self.state.borrow().vr.projection.is_vr() {
            self.vr_changed();
        }
        let words: SharedString = if ui.get_subtitle_mode() > 0 && !self.state.borrow().subtitles_hidden { p.get("sub-text").unwrap_or_default() } else { String::new() }.into();
        if let Some(h) = self.screen.borrow().as_ref().and_then(|s| s.headset()) {
            h.words(&words, video::words);
        }
        ui.set_subtitle(words);
        self.hide_pointer(&ui);
        let mut s = self.state.borrow_mut();
        if s.notice_until.is_some_and(|t| t < Instant::now()) {
            s.notice_until = None;
            ui.set_notice("".into());
        }
    }

    /// Hide a resting pointer in full screen, and the bars with it.
    fn hide_pointer(&self, ui: &Main) {
        let hide: u64 = self.opt("hide-after").parse().unwrap_or(2);
        let busy = ui.get_show_menu() || ui.get_show_adjust() || !ui.get_prompt().is_empty() || ui.get_news_open();
        let away = ui.get_full() && ui.get_has_file() && !busy && hide > 0 && self.state.borrow().last_mouse.elapsed() > Duration::from_secs(hide);
        let was = std::mem::replace(&mut self.state.borrow_mut().away, away);
        if away == was {
            return;
        }
        // Slint only looks at the pointer's shape while the mouse moves, which is too late here.
        ui.window().with_winit_window(|w| w.set_cursor_visible(!away));
        if away {
            let list = ui.get_side_shown();
            (ui.set_bottom_shown(false), ui.set_top_shown(false), ui.set_side_shown(false));
            ui.global::<Tip>().set_text("".into());
            self.preview(-1.0);
            if list {
                ui.invoke_focus_keys();
            }
        }
    }

    /// The person did something with the mouse. `at` is the pointer's place, if that is what changed.
    pub fn stir(&self, at: Option<(f64, f64)>) {
        {
            let Ok(mut s) = self.state.try_borrow_mut() else { return };
            // Some systems report a move when only the window changed.
            if at.is_some_and(|at| std::mem::replace(&mut s.mouse_at, at) == at) {
                return;
            }
            s.last_mouse = Instant::now();
            if !s.away {
                return;
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            self.hide_pointer(&ui);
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
        self.player.set("keepaspect", if active || !self.on("mpv.keepaspect") { "no" } else { "yes" }).ok();
        let hidden = self.state.borrow().subtitles_hidden;
        // Styled and picture subtitles stay with mpv, which can draw them once for each eye of flat 3D.
        let per_eye = active && !vr.projection.is_vr() && vr.layout != Layout::Mono && self.styled_subtitles();
        let was = std::mem::replace(&mut self.state.borrow_mut().per_eye, per_eye);
        if was || per_eye {
            self.apply_filters();
        }
        self.player.set("sub-visibility", if (active && !per_eye) || hidden { "no" } else { "yes" }).ok();
        ui.set_vr(active);
        ui.set_subtitle_mode(if per_eye { 0 } else { video::subtitle_mode(&vr) });
        ui.set_subtitle_depth(depth);
        ui.set_subtitle_shape(if active && !vr.projection.is_vr() { self.eye_aspect() } else { 0.0 });
        self.show_panels();
        self.feed_headset();
        ui.window().request_redraw();
    }

    /// The sleep and shut down countdown.
    fn power(&self) {
        let Some((at, what)) = self.state.borrow().power else { return };
        let left = at.saturating_duration_since(Instant::now()).as_secs();
        self.say(trf(if what == "suspend" { "Sleeping in {} s. Press any key to cancel" } else { "Shutting down in {} s. Press any key to cancel" }, &[&left.to_string()]));
        if left == 0 {
            self.state.borrow_mut().power = None;
            self.remember();
            if self.shot_path.is_none() {
                system::power(what);
            }
        }
    }

    /// Tell the desktop's media controls what changed.
    fn tell_desktop(&self, playing: bool, idle: bool, position: f64, seconds: f64) {
        let Some(desktop) = &self.desktop else { return };
        let p = &self.player;
        let new = media::Now {
            status: if playing { "Playing" } else if idle { "Stopped" } else { "Paused" },
            path: self.playing_path(),
            title: p.get("metadata/by-key/title").unwrap_or_else(|| self.playing_title()),
            artist: p.get("metadata/by-key/artist").unwrap_or_default(),
            seconds,
            position,
            volume: p.number("volume").unwrap_or(100.0) / 100.0,
            speed: p.number("speed").unwrap_or(1.0),
            repeat: self.opt("repeat"),
            shuffle: self.on("shuffle"),
            full: self.ui.upgrade().is_some_and(|ui| ui.get_full()),
        };
        let mut told = self.told.borrow_mut();
        if *told != new {
            *told = new.clone();
            desktop.send(new).ok();
        }
    }

    pub fn is_playing(&self) -> bool {
        !self.player.flag("idle-active") && !self.player.flag("pause")
    }

    /// Look around by degrees and zoom, from a gamepad.
    pub fn steer(&self, yaw: f32, pitch: f32, zoom: f32) {
        if self.state.borrow().vr.projection.is_vr() {
            self.change_vr(None, |v| {
                v.camera.turn(yaw, pitch);
                v.camera.zoom(zoom);
            });
        }
    }

    pub fn drag_over(&self, on: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_drag_over(on);
        }
    }

    pub fn use_profile(&self, file: &Path) {
        let read = std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|t| self.state.borrow_mut().store.import(&t).map_err(|e| e.to_string()));
        match read {
            Err(e) => self.say(trf("That did not work: {}", &[&e])),
            Ok(picture) => {
                options::OPTIONS.iter().for_each(|o| self.apply(o.key));
                for (key, value) in picture {
                    if let Some(name) = PICTURE.iter().find(|n| key.strip_prefix("now.") == Some(n)) {
                        self.set(name, &value);
                    }
                }
                self.show_prefs();
                self.show_panels();
                self.say(trf("Using {}", &[&title_of(&file.to_string_lossy())]));
            }
        }
    }

    /// Shape of one eye's picture as it should be seen.
    fn eye_aspect(&self) -> f32 {
        let s = self.state.borrow();
        video::eye_aspect(self.player.number("video-params/aspect").unwrap_or(1.0) as f32, s.vr.layout, s.full_eyes)
    }

    /// Show the picture in a VR headset, or stop doing so.
    fn headset(&self) {
        let mut screen = self.screen.borrow_mut();
        let Some(screen) = screen.as_mut() else { return };
        if let Some(h) = screen.headset() {
            h.stop();
            return;
        }
        let result = screen.start_headset(|event| {
            later(|app| {
                use topplayer_xr::Event;
                match event {
                    Event::Started(name) => app.say(trf("Showing in {}", &[&name])),
                    Event::Select => app.action("play"),
                    Event::Ended(why) => {
                        if let Some(s) = app.screen.borrow_mut().as_mut() {
                            s.end_headset();
                        }
                        app.say(match why {
                            Some(why) => trf("VR headset: {}", &[&tr(&why)]),
                            None => tr("The VR headset is off"),
                        });
                        if let Some(ui) = app.ui.upgrade() {
                            ui.window().request_redraw();
                        }
                    }
                }
            })
        });
        self.say(match result {
            Ok(()) => tr("Looking for the VR headset"),
            Err(e) => tr(&e),
        });
    }

    /// Hand the current frame to the headset, if one is in use.
    fn feed_headset(&self) {
        if !self.screen.borrow().as_ref().is_some_and(video::Screen::has_headset) {
            return;
        }
        let settings = self.state.borrow().vr;
        let frame = video::Frame { area: [0.0; 4], window_height: 0, source: self.source(), settings, eye_aspect: self.eye_aspect(), hdr: None };
        let screen = self.opt("headset-screen").parse().unwrap_or(70.0);
        if let Some(s) = self.screen.borrow_mut().as_mut() {
            s.feed(&frame, screen);
        }
    }

    /// Point at a place in a disc's menu. mpv wants the place in the picture, without its black bars.
    fn disc_mouse(&self, what: &str, x: f32, y: f32) {
        let n = |name: &str| self.player.number(&format!("osd-dimensions/{name}")).unwrap_or(0.0);
        let inside = |at: f32, size: f64, before: f64, after: f64| ((f64::from(at) * size - before) / (size - before - after).max(1.0)).to_string();
        self.run(&["discnav", what, &inside(x, n("w"), n("ml"), n("mr")), &inside(y, n("h"), n("mt"), n("mb"))]);
    }

    fn draw(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_has_file() {
            if let Some(screen) = self.screen.borrow_mut().as_mut() {
                screen.no_video();
            }
            return;
        }
        let hdr = self.hdr(&ui);
        let scale = ui.window().scale_factor();
        let source = self.source();
        // VR draws whole frames. Measuring each pixel of an 8K one is too much for small graphics chips.
        let huge = self.state.borrow().vr.is_active() && source.0 * source.1 > 16_000_000;
        if self.huge.replace(huge) != huge {
            self.apply("mpv.hdr-compute-peak");
        }
        let eye_aspect = self.eye_aspect();
        let s = self.state.borrow();
        let frame = video::Frame {
            area: [ui.get_video_x(), ui.get_video_y(), ui.get_video_w(), ui.get_video_h()].map(|v| v * scale),
            window_height: ui.window().size().height as i32,
            source,
            settings: s.vr,
            eye_aspect,
            hdr,
        };
        drop(s);
        if let Some(screen) = self.screen.borrow_mut().as_mut() {
            screen.draw(&frame);
        }
    }

    /// Whether and how the picture goes to the screen as HDR. Also tells mpv which kind to make.
    fn hdr(&self, ui: &Main) -> Option<video::Hdr> {
        let choice = self.opt("hdr");
        let film = matches!(self.player.get("video-params/gamma").as_deref(), Some("pq" | "hlg"));
        // Colored glasses need the colors of a normal screen. The headset gets normal frames, and
        // the layer cannot be made see-through together with the window.
        let plain = !matches!(self.state.borrow().vr.output, Output::Anaglyph(..)) && self.opt("opacity") == "100";
        let mut found = None;
        if film && plain && choice != "off" && let Some(screen) = self.screen.borrow_mut().as_mut() && !screen.has_headset() {
            #[cfg(not(target_os = "linux"))]
            let place = || None;
            #[cfg(target_os = "linux")]
            let place = || {
                use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
                ui.window().with_winit_window(|w| match (w.display_handle().ok()?.as_raw(), w.window_handle().ok()?.as_raw()) {
                    (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) => Some(hdr::Place { display: d.display.as_ptr(), surface: w.surface.as_ptr() }),
                    _ => None,
                })?
            };
            if let Some(range) = unsafe { screen.hdr_screen(place) } && (range.is_hdr() || choice == "on") {
                let peak = self.opt("hdr-peak").parse().unwrap_or(if range.is_hdr() { range.film_peak().round() as u32 } else { 1000 });
                let window = ui.window().size();
                let points = window.to_logical(ui.window().scale_factor());
                found = Some(video::Hdr { peak, window: (window.width as i32, window.height as i32), points: (points.width.round() as i32, points.height.round() as i32) });
            } else if choice == "on" && !self.hdr_refused.replace(true) && let Some(why) = screen.no_hdr() {
                let why = why.to_string();
                later(move |a| a.say(tr(&why)));
            }
        }
        let peak = found.map(|h| h.peak);
        if self.hdr_peak.replace(peak) != peak {
            self.set("target-trc", if peak.is_some() { "pq" } else { "auto" });
            self.set("target-prim", &if peak.is_some() { "bt.2020".into() } else { self.opt("mpv.target-prim") });
            self.set("target-peak", &peak.map_or("auto".into(), |p| p.to_string()));
            later(|a| a.show_badges());
        }
        found
    }

    // Menu and quick adjust

    fn show_panels(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let section = self.state.borrow().section.clone();
        let s = self.state.borrow();
        let entries = menu::MAIN.iter().map(|(id, name, gap)| {
            let section = actions::ACTIONS.iter().all(|a| a.0 != *id);
            let note = if section { "›".to_string() } else { s.keys_of(id).split(' ').next().unwrap_or("").to_string() };
            MenuEntry { id: (*id).into(), name: tr(name).into(), note: note.into(), section, gap: *gap }
        });
        replace(ui.get_menu(), entries.collect(), |m| ui.set_menu(m));
        drop(s);
        ui.set_section(section.as_str().into());
        let label = menu::MAIN.iter().find(|m| m.0 == section).map_or(section.as_str(), |m| m.1);
        ui.set_section_name(tr(label).into());
        let choices = if ui.get_show_menu() { self.choices(&section) } else { Vec::new() };
        replace(ui.get_choices(), choices.into_iter().map(|c| Choice { name: tr(&c.name).into(), note: tr(&c.note).into(), on: c.on }).collect(), |m| ui.set_choices(m));
        let tab = self.state.borrow().tab;
        ui.set_tabs(model(TABS.iter().map(|t| tr(t).into()).collect()));
        ui.set_tab(tab as i32);
        ui.set_bands(tab == 1);
        let knobs: Vec<Knob> = self.knobs(tab).into_iter().map(|(name, min, max, value, unit)| Knob { name: tr(name).into(), text: format!("{}{unit}", (value * 100.0).round() / 100.0).into(), min, max, value }).collect();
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
                let name = get(i, "title").or_else(|| get(i, "lang")).unwrap_or_else(|| trf("Track {}", &[&id]));
                (name, get(i, "codec").unwrap_or_default(), get(i, "selected").as_deref() == Some("yes"), id)
            })
            .collect()
    }

    fn knobs(&self, tab: usize) -> Knobs {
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
            0 => self.set(PICTURE[i], &(v.round() as i32).to_string()),
            1 => {
                self.state.borrow_mut().eq[i] = v.round();
                self.state.borrow_mut().store.set("eq-preset", "own");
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
        let chain = {
            let s = self.state.borrow();
            let gains: Vec<(u32, f32)> = BANDS.iter().map(|b| b.1).zip(s.eq).collect();
            s.store.sound_filters(&gains)
        };
        self.set("af", &chain);
    }

    fn reset_tab(&self) {
        let tab = self.state.borrow().tab;
        match tab {
            0 => PICTURE.iter().for_each(|k| self.set(k, "0")),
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
            let dialog = rfd::FileDialog::new().set_title(tr(title));
            let picked = if folder { dialog.pick_folder().map(|f| vec![f]) } else { dialog.pick_files() };
            let files: Vec<String> = picked.unwrap_or_default().iter().map(|p| p.to_string_lossy().into_owned()).collect();
            if !files.is_empty() {
                later(move |app| then(app, files));
            }
        });
    }

    fn save_file(&self, title: &'static str, name: String, then: impl FnOnce(&Rc<App>, PathBuf) + Send + 'static) {
        let title = tr(title);
        std::thread::spawn(move || {
            if let Some(file) = rfd::FileDialog::new().set_title(title).set_file_name(name).save_file() {
                later(move |app| then(app, file));
            }
        });
    }

    pub fn action(self: &Rc<Self>, id: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        if menu::MAIN.iter().any(|m| m.0 == id) && actions::ACTIONS.iter().all(|a| a.0 != id) {
            self.state.borrow_mut().section = id.into();
            self.show_panels();
            return;
        }
        if id != "menu" {
            ui.set_show_menu(false);
        }
        self.act(&ui, id);
    }

    /// Change an mpv number and say its new value.
    fn nudge(&self, property: &str, by: f64, label: &str, unit: &str) {
        self.run(&["add", property, &by.to_string()]);
        let value = (self.player.number(property).unwrap_or(0.0) * 100.0).round() / 100.0;
        self.say(format!("{} {value}{unit}", tr(label)));
        self.keep(property);
        self.show_panels();
    }

    /// Save a value changed by key, when it is one of the settings.
    fn keep(&self, property: &str) {
        let key = format!("mpv.{property}");
        if options::find(&key).is_some() && let Some(v) = self.player.get(property) {
            self.state.borrow_mut().store.set(&key, &v);
        }
    }

    fn skip(&self, key: &str, sign: f64) {
        let by = sign * self.opt(key).parse::<f64>().unwrap_or(5.0);
        self.run(&["seek", &by.to_string(), if by.abs() < 20.0 { "relative+exact" } else { "relative" }]);
        let at = self.player.number("time-pos").unwrap_or(0.0) + by;
        let total = self.player.number("duration").unwrap_or(0.0);
        self.say(format!("{} / {}", clock(at.clamp(0.0, total.max(0.0))), clock(total)));
    }

    /// The next sound track. It never ends in silence, muting has a button of its own.
    fn next_sound(&self) {
        let tracks = self.tracks("audio");
        let next = tracks.iter().position(|t| t.2).map_or(0, |i| (i + 1) % tracks.len());
        if let Some((name, _, on, id)) = tracks.get(next) {
            if !on {
                self.set("aid", id);
            }
            self.say(format!("{}: {} ({}/{})", tr("Sound"), tr(name), next + 1, tracks.len()));
            self.show_panels();
        }
    }

    fn next_subtitle(&self) {
        self.run(&["cycle", "sid"]);
        let name = self.tracks("sub").into_iter().find(|t| t.2).map_or("off".into(), |t| t.0);
        self.say(format!("{}: {}", tr("Subtitles"), tr(&name)));
        self.show_panels();
    }

    fn capture_folder(&self) -> PathBuf {
        let folder = PathBuf::from(self.player.get("screenshot-directory").unwrap_or_else(|| ".".into()));
        std::fs::create_dir_all(&folder).ok();
        folder
    }

    fn change_vr(&self, message: Option<String>, f: impl FnOnce(&mut Settings)) {
        f(&mut self.state.borrow_mut().vr);
        self.vr_changed();
        if let Some(m) = message {
            self.say(m);
        }
    }

    fn act(self: &Rc<Self>, ui: &Main, id: &str) {
        let vr = self.state.borrow().vr;
        match id {
            "play" => {
                if self.player.flag("idle-active") {
                    let at = self.state.borrow().lists.playing;
                    match at {
                        Some((l, i)) => self.play_at(l, i),
                        None => self.play(0),
                    }
                } else {
                    self.run(&["cycle", "pause"]);
                }
            }
            "stop" => {
                self.remember();
                self.run(&["stop"]);
            }
            "previous" => {
                self.step(-1);
            }
            "next" => {
                self.step(1);
            }
            "skip-back" => self.skip("skip-short", -1.0),
            "skip-forward" => self.skip("skip-short", 1.0),
            "skip-back-2" => self.skip("skip-medium", -1.0),
            "skip-forward-2" => self.skip("skip-medium", 1.0),
            "skip-back-3" => self.skip("skip-long", -1.0),
            "skip-forward-3" => self.skip("skip-long", 1.0),
            "frame-back" => self.run(&["frame-back-step"]),
            "frame-step" => self.run(&["frame-step"]),
            "start" => self.run(&["seek", "0", "absolute"]),
            "jump" => self.ask(Ask::Time),
            "open-link" => self.ask(Ask::Link),
            "slower" => self.nudge("speed", -0.1, "Speed", "×"),
            "faster" => self.nudge("speed", 0.1, "Speed", "×"),
            "normal-speed" => {
                self.set("speed", "1");
                self.say("Speed 1×");
            }
            "repeat-section" => {
                self.run(&["ab-loop"]);
                let point = |n| self.player.number(n).map(clock);
                self.say(match (point("ab-loop-a"), point("ab-loop-b")) {
                    (Some(a), Some(b)) => trf("Repeating {} to {}", &[&a, &b]),
                    (Some(a), None) => trf("Repeat starts at {}. Press again to set the end", &[&a]),
                    _ => tr("Repeat off"),
                });
            }
            "repeat-mode" => {
                let (next, name) = match self.opt("repeat").as_str() {
                    "off" => ("one", "This file"),
                    "one" => ("all", "Whole playlist"),
                    _ => ("off", "Off"),
                };
                self.set_opt("repeat", next);
                self.say(format!("{}: {}", tr("Repeat"), tr(name)));
            }
            "shuffle" => {
                let on = self.toggle("shuffle");
                self.say(if on { "Shuffle on" } else { "Shuffle off" });
            }
            "bookmark" => {
                if let Some(t) = self.player.number("time-pos") {
                    {
                        let mut s = self.state.borrow_mut();
                        let file = s.playing_file.clone();
                        let marks = s.history.bookmarks.entry(file).or_default();
                        marks.push(t);
                        marks.sort_by(f64::total_cmp);
                        s.history.save();
                    }
                    self.show_marks();
                    self.say(trf("Bookmark at {}", &[&clock(t)]));
                }
            }
            "next-bookmark" => {
                let now = self.player.number("time-pos").unwrap_or(0.0);
                let marks = self.bookmarks();
                match marks.iter().find(|t| **t > now + 0.5).or(marks.first()) {
                    Some(t) => self.run(&["seek", &t.to_string(), "absolute+exact"]),
                    None => self.say("No bookmarks in this file"),
                }
            }
            "next-chapter" => self.run(&["add", "chapter", "1"]),
            "previous-chapter" => self.run(&["add", "chapter", "-1"]),
            "louder" => self.nudge("volume", 5.0, "Volume", "%"),
            "quieter" => self.nudge("volume", -5.0, "Volume", "%"),
            "mute" => self.run(&["cycle", "mute"]),
            "next-sound" => self.next_sound(),
            "next-subtitle" => self.next_subtitle(),
            "sound-later" => self.nudge("audio-delay", 0.05, "Sound delay", " s"),
            "sound-earlier" => self.nudge("audio-delay", -0.05, "Sound delay", " s"),
            "subtitle-later" => self.nudge("sub-delay", 0.5, "Subtitle delay", " s"),
            "subtitle-earlier" => self.nudge("sub-delay", -0.5, "Subtitle delay", " s"),
            "subtitle-reset" => {
                self.set("sub-delay", "0");
                self.say("Subtitle delay 0 s");
            }
            "subtitle-bigger" => self.nudge("sub-scale", 0.1, "Subtitle size", "×"),
            "subtitle-smaller" => self.nudge("sub-scale", -0.1, "Subtitle size", "×"),
            "subtitle-up" => self.nudge("sub-pos", -2.0, "Subtitle position", "%"),
            "subtitle-down" => self.nudge("sub-pos", 2.0, "Subtitle position", "%"),
            "subtitles" => {
                let hidden = !self.state.borrow().subtitles_hidden;
                self.state.borrow_mut().subtitles_hidden = hidden;
                self.vr_changed();
                self.say(if hidden { "Subtitles hidden" } else { "Subtitles shown" });
            }
            "copy-subtitle" => {
                let text = self.player.get("sub-text").unwrap_or_default();
                let file = self.capture_folder().join("subtitles.txt");
                let saved = std::fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, format!("{text}\n").as_bytes()));
                self.say(if text.is_empty() { "No subtitle on screen".into() } else if saved.is_ok() { trf("Added to {}", &[&file.display().to_string()]) } else { "Could not write the file".into() });
            }
            "brightness-down" => self.nudge("brightness", -1.0, "Brightness", ""),
            "brightness-up" => self.nudge("brightness", 1.0, "Brightness", ""),
            "contrast-down" => self.nudge("contrast", -1.0, "Contrast", ""),
            "contrast-up" => self.nudge("contrast", 1.0, "Contrast", ""),
            "saturation-down" => self.nudge("saturation", -1.0, "Color", ""),
            "saturation-up" => self.nudge("saturation", 1.0, "Color", ""),
            "hue-down" => self.nudge("hue", -1.0, "Hue", ""),
            "hue-up" => self.nudge("hue", 1.0, "Hue", ""),
            "reset-colors" => {
                PICTURE.iter().for_each(|k| self.set(k, "0"));
                self.say("Colors reset");
                self.show_panels();
            }
            "rotate" => {
                let next = (self.opt("mpv.video-rotate").parse::<i32>().unwrap_or(0) + 90) % 360;
                self.set_opt("mpv.video-rotate", &next.to_string());
                self.say(trf("Rotated {}°", &[&next.to_string()]));
            }
            "mirror" => {
                self.toggle("vf.hflip");
            }
            "flip" => {
                self.toggle("vf.vflip");
            }
            "shape" => {
                let now = self.player.number("video-aspect-override").unwrap_or(-1.0);
                let at = menu::SHAPES.iter().position(|s| (s.2 - now).abs() < 0.01).unwrap_or(0);
                let next = menu::SHAPES[(at + 1) % menu::SHAPES.len()];
                self.set("video-aspect-override", next.1);
                self.say(format!("{}: {}", tr("Shape"), tr(next.0)));
            }
            "zoom-in" => self.nudge("video-zoom", 0.05, "Zoom", ""),
            "zoom-out" => self.nudge("video-zoom", -0.05, "Zoom", ""),
            "pan-left" => self.nudge("video-pan-x", -0.02, "Sideways", ""),
            "pan-right" => self.nudge("video-pan-x", 0.02, "Sideways", ""),
            "pan-up" => self.nudge("video-pan-y", -0.02, "Height", ""),
            "pan-down" => self.nudge("video-pan-y", 0.02, "Height", ""),
            "reset-picture" => {
                ["video-zoom", "video-pan-x", "video-pan-y", "panscan"].iter().for_each(|k| self.set_opt(&format!("mpv.{k}"), "0"));
                self.say("Zoom and position reset");
            }
            "vr-picture" => {
                let all = projections();
                let at = all.iter().position(|p| p.1 == vr.projection).unwrap_or(0);
                let (name, next) = all[(at + 1) % all.len()];
                self.change_vr(Some(format!("{}: {}", tr("VR picture"), tr(name))), |v| v.projection = next);
            }
            "vr-view" => {
                let (name, next) = match vr.lens {
                    Lens::Normal => ("Little planet", Lens::LittlePlanet),
                    Lens::LittlePlanet => ("Four cameras", Lens::FourCameras),
                    Lens::FourCameras => ("Normal", Lens::Normal),
                };
                self.change_vr(Some(format!("{}: {}", tr("VR view"), tr(name))), |v| v.set_lens(next));
            }
            "stereo" => {
                let (name, next) = match vr.layout {
                    Layout::Mono => ("Side by side", Layout::SideBySide),
                    Layout::SideBySide => ("Top and bottom", Layout::TopBottom),
                    Layout::TopBottom => ("Not 3D", Layout::Mono),
                };
                self.change_vr(Some(format!("{}: {}", tr("3D source"), tr(name))), |v| v.layout = next);
            }
            "stereo-output" => {
                let all = outputs();
                let at = all.iter().position(|o| o.1 == vr.output).unwrap_or(0);
                let (name, next) = all[(at + 1) % all.len()].clone();
                self.change_vr(Some(format!("{}: {}", tr("3D output"), tr(&name))), |v| v.output = next);
            }
            "swap-eyes" => self.change_vr(Some("Eyes swapped".into()), |v| v.swap_eyes = !v.swap_eyes),
            "look-left" => self.change_vr(None, |v| v.camera.turn(-5.0, 0.0)),
            "look-right" => self.change_vr(None, |v| v.camera.turn(5.0, 0.0)),
            "look-up" => self.change_vr(None, |v| v.camera.turn(0.0, 5.0)),
            "look-down" => self.change_vr(None, |v| v.camera.turn(0.0, -5.0)),
            "headset" => self.headset(),
            "look-reset" => {
                self.change_vr(None, |v| v.camera = Camera::default());
                if let Some(h) = self.screen.borrow().as_ref().and_then(|s| s.headset()) {
                    h.recenter();
                }
            }
            "narrower" => self.change_vr(None, |v| v.camera.zoom(0.93)),
            "wider" => self.change_vr(None, |v| v.camera.zoom(1.075)),
            "tilt-left" => self.change_vr(None, |v| v.camera.roll -= 5.0),
            "tilt-right" => self.change_vr(None, |v| v.camera.roll += 5.0),
            "save-frame" | "save-window" => {
                self.capture_folder();
                self.run(&["screenshot", if id == "save-frame" { "video" } else { "subtitles" }]);
                self.say("Frame saved");
            }
            "burst" => {
                self.capture_folder();
                self.run(&["screenshot", "video+each-frame"]);
                let on = !self.state.borrow().burst;
                self.state.borrow_mut().burst = on;
                self.say(if on { "Saving every frame" } else { "Stopped saving frames" });
            }
            "contact-sheet" => {
                let file = self.state.borrow().playing_file.clone();
                let out = self.capture_folder().join(format!("{} sheet.png", system::file_name(&title_of(&file))));
                self.say("Making a contact sheet…");
                std::thread::spawn(move || {
                    let result = thumbs::contact_sheet(&file, &out, 4, 5);
                    later(move |app| app.say(result.map_or_else(|e| trf("That did not work: {}", &[&e]), |()| trf("Saved {}", &[&out.display().to_string()]))));
                });
            }
            "record" => {
                if self.player.get("stream-record").is_some_and(|f| !f.is_empty()) {
                    self.set("stream-record", "");
                    self.say("Recording saved");
                } else {
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let out = self.capture_folder().join(format!("Recording {stamp}.mkv"));
                    self.set("stream-record", &out.to_string_lossy());
                    self.say("Recording. Press again to stop");
                }
            }
            "open" => self.pick_files("Open files", false, |app, f| app.open(f)),
            "open-folder" => self.pick_files("Open a folder", true, |app, f| app.open(f)),
            "add" => self.pick_files("Add to the playlist", false, |app, f| app.add(f)),
            "network" => self.ask(Ask::Folder),
            "remove" => {
                let at = self.state.borrow().lists.playing.filter(|p| p.0 == self.state.borrow().lists.shown);
                if let Some((_, i)) = at {
                    {
                        let mut s = self.state.borrow_mut();
                        s.lists.remove(i);
                        s.lists.save();
                    }
                    self.show_list();
                    self.say("Removed from the playlist");
                }
            }
            "disc-menu" => {
                self.run(&["discnav", "menu"]);
                // Some discs have only a title menu.
                slint::Timer::single_shot(Duration::from_millis(400), || {
                    later(|a| {
                        if !a.player.flag("disc-menu-active") {
                            a.run(&["discnav", "title-menu"]);
                        }
                    });
                });
            }
            "copy-frame" => self.copy_frame(),
            "copy-text" => self.copy_text(),
            "save-timing" => self.save_timing(),
            "subtitle-tools" => self.open_subtools(),
            "clip" => self.save_clip("mkv"),
            "clip-mp4" => self.save_clip("mp4"),
            "clip-gif" => self.save_clip("gif"),
            "save-sound" => self.save_sound(false),
            "save-mp3" => self.save_sound(true),
            "time-left" => {
                self.toggle("time-left");
                self.refresh();
            }
            "on-top" => {
                let on = self.toggle("on-top");
                self.say(if on { "Always on top" } else { "No longer on top" });
            }
            "compact" => {
                self.toggle("compact");
            }
            "decoder" => {
                let soft = !self.state.borrow().soft && self.player.get("hwdec-current").is_some_and(|d| d != "no" && !d.is_empty());
                self.state.borrow_mut().soft = soft;
                self.apply_filters();
                self.say(if soft { "Decoding on the processor" } else { "Decoding on the graphics card when it can" });
            }
            "open-subtitle" => self.pick_files("Load subtitles", false, |app, files| files.iter().for_each(|f| app.run(&["sub-add", f]))),
            "open-sound" => self.pick_files("Load a sound file", false, |app, files| files.iter().for_each(|f| app.run(&["audio-add", f]))),
            "favorite" => {
                let mut s = self.state.borrow_mut();
                let file = s.playing_file.clone();
                if !file.is_empty() {
                    let had = s.history.favorites.contains(&file);
                    s.history.favorites.retain(|f| *f != file);
                    if !had {
                        s.history.favorites.push(file);
                    }
                    s.history.save();
                    drop(s);
                    self.say(if had { "Removed from favorites" } else { "Added to favorites" });
                }
            }
            "fullscreen" => {
                let full = !ui.get_full();
                ui.set_full(full);
                ui.window().set_fullscreen(full);
            }
            "menu" => {
                ui.set_show_menu(!ui.get_show_menu());
                self.show_panels();
            }
            "playlist" => {
                let show = !ui.get_show_list();
                ui.set_show_list(show);
                self.state.borrow_mut().store.set("show-list", if show { "yes" } else { "no" });
            }
            "adjust" => ui.set_show_adjust(!ui.get_show_adjust()),
            "vr-panel" => {
                self.state.borrow_mut().tab = 4;
                ui.set_show_adjust(true);
                self.show_panels();
            }
            "preferences" => {
                self.show_prefs();
                self.prefs.show().ok();
                desktop::show_icon(self.prefs.as_weak());
            }
            "about" => {
                // It is the last page.
                let mut s = self.state.borrow_mut();
                s.page = usize::MAX;
                s.search.clear();
                drop(s);
                self.action("preferences");
            }
            "info" => {
                let on = !self.state.borrow().show_facts;
                self.state.borrow_mut().show_facts = on;
            }
            "half-size" => self.window_size(0.5),
            "full-size" => self.window_size(1.0),
            "one-half-size" => self.window_size(1.5),
            "double-size" => self.window_size(2.0),
            "minimise" => {
                if self.on("pause-minimised") {
                    self.set("pause", "yes");
                }
                ui.window().set_minimized(true);
            }
            "maximise" => ui.window().set_maximized(!ui.window().is_maximized()),
            "reset-tab" => self.reset_tab(),
            "quit" => {
                slint::quit_event_loop().ok();
            }
            _ => {}
        }
    }

    fn ask(&self, what: Ask) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (question, start) = match &what {
            Ask::Time => (tr("Go to a time, such as 1:02:30"), String::new()),
            Ask::Link => (tr("Paste a link to play"), String::new()),
            Ask::Folder => (tr("Network folder, such as ftp://host/films/"), String::new()),
            Ask::NewList => (tr("Name for the new list"), String::new()),
            Ask::RenameList => (tr("New name for this list"), ui.get_list_names().row_data(ui.get_list_shown() as usize).unwrap_or_default().into()),
            Ask::Profile => (tr("Name for these settings"), String::new()),
            Ask::Record(_, title) => (trf("When to record {}? Such as 21:30 for 60 (minutes)", &[title]), String::new()),
        };
        self.state.borrow_mut().prompt = what;
        ui.set_prompt_text(start.into());
        ui.set_prompt(question.into());
    }

    fn answered(&self, text: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_prompt("".into());
        }
        let (text, what) = (text.trim(), self.state.borrow().prompt.clone());
        if text.is_empty() {
            return;
        }
        match what {
            Ask::Link if text.contains("://") || Path::new(text).exists() => self.open(vec![text.into()]),
            Ask::Link => self.open(vec![format!("https://{text}")]),
            Ask::Folder => self.browse(format!("{}/", text.trim_end_matches('/')), None),
            Ask::NewList => self.new_list(text),
            Ask::RenameList => self.rename_list(text),
            Ask::Profile => {
                let file = self.config.join("profiles").join(format!("{}.toml", system::file_name(&text)));
                // The picture controls are not settings, but a profile keeps them too.
                let picture: String = PICTURE.iter().map(|k| format!("\"now.{k}\" = \"{}\"\n", self.player.number(k).unwrap_or(0.0))).collect();
                history::write(&file, &(self.state.borrow().store.export() + &picture));
                self.say(trf("Saved {}", &[text]));
            }
            Ask::Record(path, title) => self.plan(path, title, text),
            Ask::Time => match subs::seconds(text) {
                Some(t) => self.run(&["seek", &t.to_string(), "absolute+exact"]),
                None => self.say("That is not a time"),
            },
        }
    }

    fn key(self: &Rc<Self>, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let (Some(ui), Some(name)) = (self.ui.upgrade(), actions::key_name(text, ctrl, shift, alt)) else { return false };
        if self.state.borrow_mut().power.take().is_some() {
            self.say("Cancelled");
            return true;
        }
        // In a disc menu the arrows move between its buttons.
        if self.player.flag("disc-menu-active") && let Some(way) = [("Up", "up"), ("Down", "down"), ("Left", "left"), ("Right", "right"), ("Enter", "select"), ("Backspace", "prev")].iter().find(|w| w.0 == name) {
            self.run(&["discnav", way.1]);
            return true;
        }
        if name == "Escape" {
            if ui.get_show_menu() { ui.set_show_menu(false) } else if ui.get_news_open() { self.close_news() } else if ui.get_full() { self.action("fullscreen") } else { ui.set_show_adjust(false) }
            return true;
        }
        let id = {
            let s = self.state.borrow();
            actions::ACTIONS.iter().find(|a| s.keys_of(a.0).split(' ').any(|k| k == name)).map(|a| a.0)
        };
        if let Some(id) = id {
            self.action(id);
        }
        id.is_some()
    }

    /// Give an action the key that was just pressed, and take it from any other action.
    fn record_key(&self, name: &str) {
        let id = std::mem::take(&mut self.state.borrow_mut().recording);
        if name != "Escape" && !id.is_empty() {
            let mut s = self.state.borrow_mut();
            for (other, ..) in actions::ACTIONS {
                let keys = s.keys_of(other);
                if *other != id && keys.split(' ').any(|k| k == name) {
                    let rest: Vec<&str> = keys.split(' ').filter(|k| *k != name).collect();
                    s.store.set(&format!("key.{other}"), &rest.join(" "));
                }
            }
            // Backspace and Delete are usable keys, so clearing is done by giving the key away.
            s.store.set(&format!("key.{id}"), name);
        }
        self.show_prefs();
        self.show_panels();
    }

    /// Test input: `move X Y`, `click X Y`, `right-click X Y`, `key K`, `wait`, `menu`, `SECTION=N`, or an action name.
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
            "click" | "prefs-click" => {
                let window = if words[0] == "click" { ui.window() } else { self.prefs.window() };
                let (position, button) = (place(), PointerEventButton::Left);
                window.dispatch_event(WindowEvent::PointerMoved { position });
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
                window.dispatch_event(WindowEvent::PointerReleased { position, button });
            }
            "key" => {
                let text = actions::key_text(words.get(1).copied().unwrap_or(" "));
                ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                ui.window().dispatch_event(WindowEvent::KeyReleased { text });
            }
            "wait" => {}
            "right-click" => {
                let (position, button) = (place(), PointerEventButton::Right);
                ui.window().dispatch_event(WindowEvent::PointerMoved { position });
                ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
                ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            }
            "sections" => println!("section = {}, open = {}, entries = {}", ui.get_section(), ui.get_section_open(), ui.get_choices().row_count()),
            "menu" => {
                ui.set_show_menu(true);
                ui.set_section_open(true);
                self.show_panels();
            }
            "page" => {
                self.state.borrow_mut().page = words[1].parse().unwrap_or(0);
                self.action("preferences");
            }
            "print" => println!("{} = {}", words[1], self.player.get(words[1]).unwrap_or_default()),
            "badges" => println!("badges = {}", ui.get_badges().iter().map(|b| b.text.to_string()).collect::<Vec<_>>().join(" | ")),
            "list" => println!("list = {}", ui.get_items().iter().map(|i| format!("{}{} [{}]", if i.current { "*" } else { "" }, i.name, i.meta)).collect::<Vec<_>>().join(" | ")),
            "choices" => println!("choices = {}", self.choices(&words[1..].join(" ")).iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(" | ")),
            "item" => self.state.borrow_mut().item = words[1].parse().ok(),
            "open-file" => self.open(vec![words[1..].join(" ")]),
            "add-file" => self.add(vec![words[1..].join(" ")]),
            "answer" => self.answered(&words[1..].join(" ")),
            "facts" => println!("{}", self.facts()),
            "pointer" => println!("pointer = {}, bars = {} {} {}", if self.state.borrow().away { "hidden" } else { "shown" }, ui.get_top_shown(), ui.get_bottom_shown(), ui.get_side_shown()),
            "update" => println!("update = {}", self.update_text()),
            "update-act" => self.update_act(words[1]),
            "notice" => println!("notice = {}", ui.get_notice()),
            "sub" => self.subtool(words[1]),
            "sub-lines" => println!("{}", self.lines_text()),
            "sub-pick" => self.pick_line(words[1].parse().unwrap_or(0)),
            "sub-page" => self.subtools.set_page(words[1].parse().unwrap_or(0)),
            "sub-status" => println!("status = {}", self.subtools.get_status()),
            "sub-shot" | "prefs-shot" => {
                let shot = if words[0] == "sub-shot" { self.subtools.window().take_snapshot() } else { self.prefs.window().take_snapshot() }.expect("window picture");
                image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec()).expect("size").save(words[1]).expect("save");
            }
            "second" => println!("second output is {:?} s behind", self.second_gap().map(|g| (g * 1000.0).round() / 1000.0)),
            "opt" => self.set_opt(words[1], words[2]),
            _ => match step.split_once('=') {
                Some((section, i)) => {
                    self.state.borrow_mut().section = section.into();
                    self.choose(i.parse().unwrap_or(0));
                }
                None => self.action(step),
            },
        }
    }
}

impl State {
    fn keys_of(&self, id: &str) -> String {
        self.store.custom(&format!("key.{id}")).cloned().unwrap_or_else(|| actions::ACTIONS.iter().find(|a| a.0 == id).map_or("", |a| a.2).to_string())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tools::stand_in();
    system::console();
    let mut files = Vec::new();
    let (mut shot_path, mut script, mut mpv_options) = (None, Vec::new(), Vec::new());
    let mut alone = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" => {
                println!("TopPlayer {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            #[cfg(target_os = "linux")]
            "--install" | "--uninstall" => {
                return Ok(system::menu_entry(arg == "--install")?);
            }
            "--help" => {
                println!("Usage: topplayer [files, folders or links]\n\n  --mpv NAME=VALUE  change an mpv setting\n  --new-window      do not use a window that is already open\n  --install         add this file to the app menu, with its icon (Linux)\n  --uninstall       take it out of the app menu\n\nTesting:\n  --shot FILE.ppm   save the window after two seconds and quit\n  --do ACTION       run a menu action first, or SECTION=NUMBER to pick a choice");
                return Ok(());
            }
            "--shot" => shot_path = args.next().map(PathBuf::from),
            "--do" => script.extend(args.next()),
            "--mpv" => mpv_options.extend(args.next()),
            "--new-window" => alone = true,
            _ => files.push(arg),
        }
    }

    // Tests keep their settings apart from the real ones.
    let (config, data) = match std::env::var_os("TOPPLAYER_HOME") {
        Some(dir) => (PathBuf::from(&dir), PathBuf::from(&dir)),
        None if shot_path.is_some() => {
            let dir = std::env::temp_dir().join(format!("topplayer-{}", std::process::id()));
            (dir.clone(), dir)
        }
        None => system::folders(),
    };
    let store = options::Store::load(config.join("settings.toml"));
    let history = history::History::load(data.join("history.toml"));
    // Tests stand on their own unless they bring a settings folder and a private bus.
    let real = shot_path.is_none() || std::env::var_os("TOPPLAYER_HOME").is_some();
    if !files.is_empty() && !alone && shot_path.is_none() && store.get("one-window") == "yes" {
        let full: Vec<String> = files.iter().map(|f| if f.contains("://") { f.clone() } else { std::path::absolute(f).map_or(f.clone(), |p| p.to_string_lossy().into_owned()) }).collect();
        if media::hand_over(&full) {
            return Ok(());
        }
    }

    // OpenGL ES corrupts GPU-decoded frames on NVIDIA (seen with 620.85), so it is only a fallback
    // for devices without desktop OpenGL.
    let backend = slint::BackendSelector::new().backend_name("winit".into()).renderer_name("femtovg".into());
    if std::env::var_os("TOPPLAYER_GLES").is_some() { backend.require_opengl_es() } else { backend.require_opengl() }.select()?;
    let ui = Main::new()?;
    slint::set_xdg_app_id("topplayer")?;
    let player = Player::new(&[
        ("vo", "libmpv"),
        ("hwdec", "auto-safe"),
        ("config", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("keep-open", "yes"),
        ("idle", "yes"),
        ("volume-max", "150"),
        // Show a subtitle track even when the file does not mark one as default.
        ("subs-fallback", "yes"),
        ("audio-client-name", "TopPlayer"),
        ("screenshot-template", "%F %wH.%wM.%wS.%wT"),
    ])?;
    if shot_path.is_some() {
        // Tests never make a sound.
        player.set("ao", "null")?;
    }
    let mpv_later = mpv_options.clone();
    for option in &mpv_options {
        let (name, value) = option.split_once('=').unwrap_or((option, "yes"));
        player.set(name, value)?;
    }
    for name in ["pause", "eof-reached", "duration", "volume", "mute", "track-list", "sub-text", "video-params", "idle-active"] {
        player.observe(name)?;
    }
    let app = Rc::new(App {
        ui: ui.as_weak(),
        prefs: Preferences::new()?,
        subtools: Subtitles::new()?,
        editor: Default::default(),
        second: RefCell::new(None),
        desktop: (real && store.get("media-keys") == "yes").then(media::start),
        told: Default::default(),
        hdr_peak: Cell::new(None),
        hdr_refused: Cell::new(false),
        update: Default::default(),
        huge: Cell::new(false),
        player: player.clone(),
        state: RefCell::new(State {
            lists: lists::Lists::load(data.join("playlists.toml")), item: None, soft: false, guess: Default::default(), eyes: None, both_as: Default::default(), per_eye: false, waiting: files,
            store, history, page: 0, search: String::new(), recording: String::new(), played: Vec::new(), power: None, playing_file: String::new(), loading: String::new(), show_facts: false, prompt: Ask::Time, awake: None,
            filter: String::new(), vr: Settings::default(), full_eyes: None, subtitle_depth: 0.0, section: "VR picture".into(), tab: 0, eq: [0.0; 10], drag: None,
            burst: false, subtitles_hidden: false, notice_until: None, last_mouse: Instant::now(), mouse_at: (-1.0, -1.0), away: false, pointed: (0.0, 0.0), preview: None,
        }),
        config,
        data,
        screen: RefCell::new(None),
        preview_shown: Cell::new(-1.0),
        thumbs: thumbs::start(|t, picture| later(move |app| app.show_preview(t, &picture))),
        shot: Cell::new(None),
        shot_path,
    });
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    app.serve_eyes();
    ui.global::<Words>().on_translate(|t| tr(&t).into());
    app.prefs.global::<Words>().on_translate(|t| tr(&t).into());
    app.subtools.global::<Words>().on_translate(|t| tr(&t).into());
    if real {
        pad::start();
    }
    options::OPTIONS.iter().filter(|o| !o.key.starts_with("vf.") && !o.key.starts_with("af.")).for_each(|o| app.apply(o.key));
    app.apply_eq();
    if app.shot_path.is_some() {
        player.set("ao", "null")?;
    }
    // Options given on the command line win over saved settings.
    for option in &mpv_later {
        let (name, value) = option.split_once('=').unwrap_or((option, "yes"));
        player.set(name, value)?;
    }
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
    // Real mice report through App::watch_window.
    on!(on_mouse_active, |a| if a.shot_path.is_some() { a.stir(None) });
    on!(on_set_volume, |a, v| {
        a.set("mute", "no");
        a.set("volume", &v.round().to_string())
    });
    on!(on_play_item, |a, i| a.play(i as usize));
    on!(on_pick_list, |a, i| a.pick_list(i as usize));
    on!(on_item_menu, |a, i, y| {
        {
            let mut s = a.state.borrow_mut();
            (s.item, s.section) = (usize::try_from(i).ok(), "Playlist".into());
        }
        if let Some(ui) = a.ui.upgrade() {
            ui.set_menu_x((ui.get_video_w() - if ui.get_full() || ui.get_bare() { 860.0 } else { 548.0 }).max(0.0));
            ui.set_menu_y((y - ui.get_video_y()).max(0.0));
            ui.set_show_menu(true);
            ui.set_section_y(0.0);
            ui.set_section_open(true);
            a.show_panels();
        }
    });
    on!(on_open_section, |a, id| {
        a.state.borrow_mut().section = id.into();
        a.show_panels();
    });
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
    on!(on_pointed, |a, x, y| {
        a.state.borrow_mut().pointed = (x, y);
        if a.player.flag("disc-menu-active") {
            a.disc_mouse("mouse-move", x, y);
        }
    });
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
            let sign = if s.store.get("vr-invert") == "yes" { -1.0 } else { 1.0 };
            s.vr.camera.drag((x - px) * sign, (y - py) * sign, width);
        }
        a.vr_changed()
    });
    on!(on_video_clicked, |a| {
        // A drag that looked around is not a click.
        let far = a.state.borrow_mut().drag.take().map_or(0.0, |d| d.2);
        if a.player.flag("disc-menu-active") {
            let (x, y) = a.state.borrow().pointed;
            a.disc_mouse("mouse-click", x, y)
        } else if far < 6.0 {
            a.action(&a.opt("click"))
        }
    });
    on!(on_double_clicked, |a| a.action(&a.opt("double-click")));
    on!(on_middle_clicked, |a| a.action(&a.opt("middle-click")));
    on!(on_prompted, |a, text| a.answered(&text));
    on!(on_news_act, |a, act| a.update_act(&act));
    on!(on_news_quiet, |a, quiet| a.set_news_quiet(quiet));
    on!(on_news_close, |a| a.close_news());
    {
        let show = app.clone();
        ui.on_menu_opened(move || show.show_panels());
        let p = &app.prefs;
        let a = app.clone();
        p.on_pick_page(move |i| {
            {
                let mut s = a.state.borrow_mut();
                (s.page, s.search) = (i as usize, String::new());
            }
            a.show_prefs();
        });
        let a = app.clone();
        p.on_search(move |text| {
            a.state.borrow_mut().search = text.into();
            a.show_prefs();
        });
        let a = app.clone();
        p.on_change(move |key, value| {
            // "#3" is the fourth choice of a list.
            let value = match (value.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()), options::find(&key).map(|o| &o.kind)) {
                (Some(i), Some(options::Kind::Pick(list))) => list[i].1.to_string(),
                _ => value.to_string(),
            };
            if a.opt(&key) != value {
                a.set_opt(&key, &value);
            }
        });
        let a = app.clone();
        p.on_slide(move |key, v| {
            let Some(options::Kind::Range(_, _, step, _)) = options::find(&key).map(|o| &o.kind) else { return };
            let v = ((v / step).round() * step * 1000.0).round() / 1000.0;
            a.set_opt(&key, &v.to_string());
        });
        let a = app.clone();
        p.on_record(move |id| {
            a.state.borrow_mut().recording = id.into();
            a.show_prefs();
        });
        let a = app.clone();
        p.on_key(move |text, ctrl, shift, alt| {
            if let Some(name) = actions::key_name(&text, ctrl, shift, alt) {
                a.record_key(&name);
            }
        });
        let a = app.clone();
        p.on_restore(move || {
            a.state.borrow_mut().store.reset(|_| false);
            options::OPTIONS.iter().for_each(|o| a.apply(o.key));
            a.show_prefs();
            a.show_panels();
        });
        let a = app.clone();
        p.on_done(move || {
            a.prefs.hide().ok();
        });
        let a = app.clone();
        p.on_news_act(move |act| a.update_act(&act));
        p.set_version(trf("Version {}", &[env!("CARGO_PKG_VERSION")]).into());
        let part = |name: &str| app.player.get(name).unwrap_or_default();
        p.set_parts(trf("Built on {}, ffmpeg {} and Slint", &[&part("mpv-version"), &part("ffmpeg-version")]).into());
        let a = app.clone();
        p.on_visit(move |page| {
            let address = format!("{}{page}", env!("CARGO_PKG_REPOSITORY"));
            if a.shot_path.is_some() { println!("visit = {address}") } else { system::open_outside(address) }
        });
    }
    {
        let w = &app.subtools;
        macro_rules! tool {
            ($set:ident, |$a:ident, $arg:ident| $body:expr) => {{
                let $a = app.clone();
                w.$set(move |$arg| $body);
            }};
        }
        tool!(on_act, |a, id| a.subtool(&id));
        tool!(on_pick, |a, i| a.pick_line(i as usize));
        tool!(on_use, |a, i| a.use_found(i as usize));
        tool!(on_search, |a, text| a.search_lines(&text));
    }
    on!(on_wheel, |a, delta, ctrl| {
        let vr = a.state.borrow().vr.projection.is_vr();
        if vr != ctrl {
            a.state.borrow_mut().vr.camera.zoom(if delta > 0.0 { 0.93 } else { 1.075 });
            a.vr_changed();
        } else {
            match a.opt("wheel").as_str() {
                "volume" => a.action(if delta > 0.0 { "louder" } else { "quieter" }),
                "seek" => a.action(if delta > 0.0 { "skip-forward" } else { "skip-back" }),
                _ => {}
            }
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
            let redraw = || {
                later(|app| {
                    app.feed_headset();
                    if let Some(ui) = app.ui.upgrade() {
                        ui.window().request_redraw();
                    }
                })
            };
            match unsafe { video::Screen::new(&a.player, *get_proc_address, redraw) } {
                Ok(screen) => {
                    *a.screen.borrow_mut() = Some(screen);
                    later(|app| {
                        let files = std::mem::take(&mut app.state.borrow_mut().waiting);
                        if !files.is_empty() {
                            app.open(files);
                        }
                        app.watch_window();
                        desktop::show_icon(app.ui.clone());
                        app.first_look();
                    });
                }
                Err(e) => eprintln!("Could not start video output: {e}"),
            }
        }
        slint::RenderingState::BeforeRendering => a.draw(),
        slint::RenderingState::AfterRendering => {
            if let Some(screen) = a.screen.borrow().as_ref() {
                screen.swapped();
                // Shutter glasses need the other eye on every refresh, also between video frames.
                let vr = a.state.borrow().vr;
                if vr.output == Output::FrameSequential && vr.layout != Layout::Mono && let Some(ui) = a.ui.upgrade() {
                    ui.window().request_redraw();
                }
                let opacity: f32 = a.opt("opacity").parse().unwrap_or(100.0);
                if opacity < 100.0 {
                    screen.fade(opacity / 100.0);
                }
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

    ui.set_show_list(app.opt("show-list") != "no");
    app.show_list();
    app.show_panels();
    let timer = slint::Timer::default();
    let a = app.clone();
    let started = Instant::now();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(200), move || {
        a.refresh();
        if a.shot_path.is_some() {
            // One scripted step per tick, so the window settles in between like with a real person.
            if started.elapsed() > Duration::from_millis(1200) && !script.is_empty() {
                let step = script.remove(0);
                // `wait 10` holds for ten ticks.
                if let Some(n) = step.strip_prefix("wait ").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n > 1) {
                    script.insert(0, format!("wait {}", n - 1));
                }
                a.scripted(&step);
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
    #[cfg(target_os = "macos")]
    mac::listen();
    ui.run()?;
    app.remember();
    app.stay_awake(false);
    app.finish_update();
    APP.with(|a| a.borrow_mut().take());
    Ok(())
}
