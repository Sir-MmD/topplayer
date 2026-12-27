//! The right-click menu: its sections and what each entry does.

use crate::options::{self, Kind};
use crate::lang::{tr, trf};
use crate::{App, Ask, clock, outputs, projections, title_of};
use std::path::Path;
use std::rc::Rc;
use topplayer_vr::{Camera, Layout, Lens};

/// Entry, label, gap below. Entries that are not actions open a section with that name.
pub const MAIN: &[(&str, &str, bool)] = &[
    ("open", "Open files…", false), ("Open", "Open more", false), ("Recent", "Recent", false), ("Favorites", "Favorites", false), ("Playlist", "Playlist", false), ("TV", "TV channels", true),
    ("VR picture", "VR picture", false), ("VR view", "VR view", false), ("3D source", "3D source", false), ("3D output", "3D output", false), ("headset", "VR headset", true),
    ("Playback", "Playback", false), ("Chapters", "Chapters and bookmarks", false), ("Speed", "Speed", true),
    ("Picture shape", "Picture shape", false), ("Picture", "Picture", false), ("Effects", "Video effects", false), ("Sound", "Sound", false), ("Sound effects", "Sound effects", false), ("Subtitles", "Subtitles", false), ("Second subtitles", "Second subtitles", false), ("subtitle-tools", "Subtitle tools…", true),
    ("Capture", "Capture", false), ("Window", "Window", false), ("Profiles", "Profiles", false), ("adjust", "Quick adjust", false), ("info", "Information", false), ("preferences", "Preferences…", false), ("about", "About TopPlayer", false), ("quit", "Quit", false),
];

pub const SHAPES: &[(&str, &str, f64)] = &[("As recorded", "-1", -1.0), ("4:3", "4:3", 4.0 / 3.0), ("16:9", "16:9", 16.0 / 9.0), ("16:10", "16:10", 1.6), ("1.85:1", "1.85", 1.85), ("2.35:1", "2.35", 2.35)];
const SPEEDS: [f64; 10] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];

type Act = Box<dyn Fn(&Rc<App>)>;

pub struct Item {
    pub name: String,
    pub note: String,
    pub on: bool,
    act: Act,
}

pub fn item(name: impl Into<String>, note: impl Into<String>, on: bool, act: impl Fn(&Rc<App>) + 'static) -> Item {
    Item { name: name.into(), note: note.into(), on, act: Box::new(act) }
}

fn files(list: &[String]) -> Vec<Item> {
    list.iter().map(|f| { let file = f.clone(); item(title_of(f), "", false, move |a: &Rc<App>| a.open(vec![file.clone()])) }).collect()
}

/// DVD images keep their structure in a VIDEO_TS folder, whose name is near the start of the image.
fn is_dvd(path: &str) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(4 << 20).read_to_end(&mut head)).ok();
    head.windows(8).any(|w| w == b"VIDEO_TS") || Path::new(path).join("VIDEO_TS").exists()
}

impl App {
    /// Actions by id, with their keys.
    fn acts(&self, ids: &[&'static str]) -> Vec<Item> {
        let s = self.state.borrow();
        ids.iter().filter_map(|id| crate::actions::ACTIONS.iter().find(|a| a.0 == *id)).map(|(id, label, _)| item(*label, s.keys_of(id).split(' ').next().unwrap_or(""), false, move |a: &Rc<App>| a.action(id))).collect()
    }

    /// Settings of a page: a click switches them, or moves to the next value.
    fn settings(&self, page: &str, only: impl Fn(&str) -> bool) -> Vec<Item> {
        options::OPTIONS
            .iter()
            .filter(|o| o.page == page && only(o.key))
            .filter_map(|o| {
                let value = self.opt(o.key);
                match &o.kind {
                    Kind::Switch => Some(item(o.name, "", value == "yes", move |a: &Rc<App>| {
                        a.toggle(o.key);
                    })),
                    Kind::Pick(list) => {
                        let at = list.iter().position(|p| p.1 == value);
                        let next = list[at.map_or(0, |i| (i + 1) % list.len())].1;
                        Some(item(o.name, at.map_or(value.as_str(), |i| list[i].0), value != o.default, move |a: &Rc<App>| a.set_opt(o.key, next)))
                    }
                    // Steps through off, light, medium and strong.
                    Kind::Range(min, max, step, unit) if *min == 0.0 => {
                        let now: f32 = value.parse().unwrap_or(0.0);
                        let next = [max / 6.0, max / 3.0, max * 2.0 / 3.0].into_iter().map(|v| (v / step).round() * step).find(|v| *v > now + step / 2.0).unwrap_or(0.0);
                        Some(item(o.name, if now == 0.0 { "off".into() } else { format!("{now:.1}{unit}") }, now != 0.0, move |a: &Rc<App>| a.set_opt(o.key, &format!("{next:.2}"))))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    pub fn choices(&self, section: &str) -> Vec<Item> {
        let s = self.state.borrow();
        let (vr, full) = (s.vr, s.full_eyes == Some(true));
        let (recent, favorites) = (s.history.recent.clone(), s.history.favorites.clone());
        drop(s);
        match section {
            "Open" => {
                let mut out = self.acts(&["open-folder", "open-link", "network", "open-subtitle", "open-sound"]);
                for (name, link) in [("DVD", "dvd://"), ("DVD, start in its menu", "dvd://menu"), ("Blu-ray", "bd://"), ("Blu-ray, start in its menu", "bd://menu"), ("Audio CD", "cdda://")] {
                    // Reading audio CDs is only built in on Linux.
                    if link == "cdda://" && !cfg!(target_os = "linux") {
                        continue;
                    }
                    out.push(item(name, "", false, move |a: &Rc<App>| a.open(vec![link.into()])));
                }
                out.push(item("Webcam", "", false, |a: &Rc<App>| match crate::system::webcam() {
                    Some(link) => a.open(vec![link]),
                    None => a.say(tr("No webcam found")),
                }));
                out.push(item("Disc image or folder…", "", false, |a: &Rc<App>| a.pick_files("Open a disc image", false, |a, f| a.open(vec![format!("{}://menu/{}", if is_dvd(&f[0]) { "dvd" } else { "bd" }, f[0])]))));
                out.extend(self.timer_choices());
                out
            }
            "Playlist" => self.list_choices(),
            "TV" => self.tv_choices(),
            "Profiles" => self.profile_choices(),
            "Recent" => {
                let mut out = files(&recent);
                if !out.is_empty() {
                    out.push(item("Clear this list", "", false, |a: &Rc<App>| {
                        let mut s = a.state.borrow_mut();
                        s.history.recent.clear();
                        s.history.positions.clear();
                        s.history.save();
                    }));
                }
                out
            }
            "Favorites" => self.acts(&["favorite"]).into_iter().chain(files(&favorites)).collect(),
            "VR picture" => projections().into_iter().map(|(n, p)| item(n, "", p == vr.projection, move |a: &Rc<App>| a.change_vr(None, |v| v.projection = p))).collect(),
            "VR view" => [("Normal", Lens::Normal), ("Little planet", Lens::LittlePlanet), ("Four cameras", Lens::FourCameras)]
                .into_iter()
                .map(|(n, l)| item(n, "", vr.lens == l, move |a: &Rc<App>| a.change_vr(None, |v| v.set_lens(l))))
                .chain([
                    item("Repeat 180° behind you", "", vr.wrap_180, |a: &Rc<App>| a.change_vr(None, |v| v.wrap_180 = !v.wrap_180)),
                    item("Look straight ahead", "Home", false, |a: &Rc<App>| a.change_vr(None, |v| v.camera = Camera::default())),
                ])
                .collect(),
            "3D source" => [("Not 3D", Layout::Mono), ("Side by side", Layout::SideBySide), ("Top and bottom", Layout::TopBottom)]
                .into_iter()
                .map(|(n, l)| item(n, "", vr.layout == l, move |a: &Rc<App>| a.change_vr(None, |v| v.layout = l)))
                .chain([
                    item("Swap left and right", "Ctrl+J", vr.swap_eyes, |a: &Rc<App>| a.change_vr(None, |v| v.swap_eyes = !v.swap_eyes)),
                    item("Mirror each eye", "", vr.mirror, |a: &Rc<App>| a.change_vr(None, |v| v.mirror = !v.mirror)),
                    item("Each eye has its full size", "", full, move |a: &Rc<App>| {
                        a.state.borrow_mut().full_eyes = if full { None } else { Some(true) };
                        a.vr_changed();
                    }),
                ])
                .collect(),
            "3D output" => outputs().into_iter().map(|(n, o)| item(n, "", o == vr.output, move |a: &Rc<App>| a.change_vr(None, |v| v.output = o))).collect(),
            "Playback" => self.acts(&["play", "stop", "previous", "next", "start", "jump", "frame-back", "frame-step", "repeat-section"]).into_iter().chain(self.settings("Playback", |k| ["resume", "autoplay", "repeat", "shuffle", "at-end", "mpv.audio-pitch-correction"].contains(&k))).collect(),
            "Chapters" => {
                let now = self.player.number("chapter").unwrap_or(-1.0) as i64;
                let count = self.player.number("chapter-list/count").unwrap_or(0.0) as i64;
                // Films on a disc, or the cuts of a film in one file.
                let titles = self.player.number("edition-list/count").unwrap_or(0.0) as i64;
                let playing = self.player.number("edition").unwrap_or(-1.0) as i64;
                let mut out: Vec<Item> = (0..if titles > 1 { titles } else { 0 })
                    .map(|i| {
                        let name = self.player.get(&format!("edition-list/{i}/title")).filter(|t| !t.is_empty()).unwrap_or_else(|| trf("Title {}", &[&(i + 1).to_string()]));
                        item(name, "", i == playing, move |a: &Rc<App>| a.set("edition", &i.to_string()))
                    })
                    .collect();
                out.extend((0..count).map(|i| {
                        let title = self.player.get(&format!("chapter-list/{i}/title")).filter(|t| !t.is_empty()).unwrap_or_else(|| trf("Chapter {}", &[&(i + 1).to_string()]));
                        let at = clock(self.player.number(&format!("chapter-list/{i}/time")).unwrap_or(0.0));
                        item(title, at, i == now, move |a: &Rc<App>| a.set("chapter", &i.to_string()))
                }));
                out.extend(self.acts(&["bookmark"]));
                out.extend(self.bookmarks().into_iter().map(|t| item("Bookmark", clock(t), false, move |a: &Rc<App>| a.run(&["seek", &t.to_string(), "absolute+exact"]))));
                if !self.bookmarks().is_empty() {
                    out.push(item("Remove all bookmarks", "", false, |a: &Rc<App>| {
                        {
                            let mut s = a.state.borrow_mut();
                            let file = s.playing_file.clone();
                            s.history.bookmarks.remove(&file);
                            s.history.save();
                        }
                        a.show_marks();
                    }));
                }
                out
            }
            "Speed" => {
                let now = self.player.number("speed").unwrap_or(1.0);
                SPEEDS.into_iter().map(|v| item(format!("{v}×"), "", (now - v).abs() < 0.01, move |a: &Rc<App>| a.set("speed", &v.to_string()))).collect()
            }
            "Picture shape" => {
                let now = self.player.number("video-aspect-override").unwrap_or(-1.0);
                SHAPES.iter().map(|(n, v, a)| item(*n, "", (now - a).abs() < 0.01 || (*a < 0.0 && now <= 0.0), move |app: &Rc<App>| app.set("video-aspect-override", v))).chain(self.settings("Picture", |k| ["mpv.keepaspect", "mpv.panscan", "vf.crop", "vf.pad"].contains(&k))).collect()
            }
            "Picture" => self.settings("Picture", |k| ["mpv.video-rotate", "vf.hflip", "vf.vflip", "mpv.video-margin-ratio-bottom"].contains(&k)).into_iter().chain(self.settings("Video", |k| !["shaders", "mpv.video-sync", "mpv.cscale"].contains(&k))).chain(self.acts(&["zoom-in", "zoom-out", "reset-picture"])).collect(),
            "Effects" => self.settings("Effects", |_| true),
            "Sound effects" => self.settings("Sound", |k| k.starts_with("af.") || k == "eq-preset"),
            "Sound" => {
                let mut out: Vec<Item> = self.tracks("audio").into_iter().map(|(name, codec, on, id)| item(name, codec, on, move |a: &Rc<App>| a.set("aid", &id))).collect();
                out.extend(self.acts(&["open-sound", "mute"]));
                let device = self.opt("mpv.audio-device");
                out.extend(self.sound_devices().into_iter().map(|(name, label)| item(label, "output", name == device, move |a: &Rc<App>| a.set_opt("mpv.audio-device", &name))));
                out.extend(self.settings("Sound", |k| ["mpv.audio-channels", "mpv.audio-spdif", "mpv.audio-exclusive", "visual"].contains(&k)));
                let second = self.opt("second-output");
                if !second.is_empty() {
                    out.push(item("Second output off", "", true, |a: &Rc<App>| a.set_opt("second-output", "")));
                }
                out.extend(self.sound_devices().into_iter().filter(|d| d.0 != "auto").map(|(name, label)| item(label, "second output", name == second, move |a: &Rc<App>| a.set_opt("second-output", &name))));
                out
            }
            "Subtitles" | "Second subtitles" => {
                let second = section != "Subtitles";
                let property = if second { "secondary-sid" } else { "sid" };
                let now = self.player.get(property).unwrap_or_default();
                let mut out = vec![item("Off", "", now == "no", move |a: &Rc<App>| a.set(property, "no"))];
                out.extend(self.tracks("sub").into_iter().map(|(name, codec, _, id)| item(name, codec, id == now, move |a: &Rc<App>| a.set(property, &id))));
                if !second {
                    out.extend(self.acts(&["open-subtitle", "subtitles", "subtitle-earlier", "subtitle-later", "subtitle-reset", "save-timing", "copy-text", "copy-subtitle"]));
                    out.extend(self.settings("Subtitles", |k| !["mpv.sub-fix-timing", "mpv.sub-align-x"].contains(&k)));
                }
                out
            }
            "Capture" => self.acts(&["save-frame", "save-window", "copy-frame", "burst", "contact-sheet", "record", "repeat-section", "clip", "clip-mp4", "clip-gif", "save-sound", "save-mp3"]),
            "Window" => self.acts(&["fullscreen", "half-size", "full-size", "one-half-size", "double-size", "minimise", "playlist"]).into_iter().chain(self.settings("Window", |k| !["one-window", "media-keys"].contains(&k))).collect(),
            _ => Vec::new(),
        }
    }

    fn sound_devices(&self) -> Vec<(String, String)> {
        let count = self.player.number("audio-device-list/count").unwrap_or(0.0) as usize;
        (0..count.min(12)).filter_map(|i| Some((self.player.get(&format!("audio-device-list/{i}/name"))?, self.player.get(&format!("audio-device-list/{i}/description"))?))).collect()
    }

    /// Saved sets of settings.
    fn profile_choices(&self) -> Vec<Item> {
        let mut names: Vec<_> = std::fs::read_dir(self.config.join("profiles")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
        names.sort();
        let mut out = vec![item("Save the settings as…", "", false, |a: &Rc<App>| a.ask(Ask::Profile))];
        for file in &names {
            let file = file.clone();
            out.push(item(title_of(&file.to_string_lossy()), "", false, move |a: &Rc<App>| a.use_profile(&file)));
        }
        for file in names {
            out.push(item(trf("Delete {}", &[&title_of(&file.to_string_lossy())]), "", false, move |_: &Rc<App>| {
                std::fs::remove_file(&file).ok();
            }));
        }
        out
    }

    pub fn choose(self: &Rc<Self>, i: usize) {
        let section = self.state.borrow().section.clone();
        if let Some(chosen) = self.choices(&section).into_iter().nth(i) {
            (chosen.act)(self);
        }
        self.show_panels();
    }
}
