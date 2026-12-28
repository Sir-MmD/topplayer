//! What plays: opening files, playlists, network folders, TV channels and timed recordings.

use crate::lang::{tr, trf};
use crate::lists::{Entry, Sort, expand};
use crate::menu::{Item, item};
use crate::{App, Ask, PlayItem, clock, later, model, projections, title_of};
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use topplayer_vr::{Layout, from_name};

const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "ttml"];

/// A recording that starts by itself while the player runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub path: String,
    pub title: String,
    /// Seconds since 1970.
    pub start: i64,
    pub minutes: u32,
}

/// `21:30 for 60`, or `21:30 60`, as hour, minute and length.
fn parse_when(text: &str) -> Option<(u32, u32, u32)> {
    let mut words = text.split_whitespace().filter(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    let (h, m) = words.next()?.split_once(':')?;
    let (h, m, long) = (h.parse().ok()?, m.parse().ok()?, words.next()?.parse().ok()?);
    (h < 24 && m < 60 && long > 0).then_some((h, m, long))
}

/// The next time the clock shows `h:m`.
fn next_time(h: u32, m: u32) -> Option<i64> {
    let now = Local::now();
    (0..=1).find_map(|day| {
        let date = now.date_naive() + chrono::Days::new(day);
        let at = Local.from_local_datetime(&date.and_hms_opt(h, m, 0)?).earliest()?;
        (at > now).then(|| at.timestamp())
    })
}

/// Channel names from a dvb channel file: the text before the first colon.
fn channels(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(':')).filter_map(|l| l.split(':').next()).map(|n| n.split(';').next().unwrap_or(n).to_string()).collect()
}

/// Save a stream to `out` in the background, without showing or playing it.
pub fn record(path: &str, length: Duration, out: &Path) -> Result<(), String> {
    use topplayer_core::{Event, Player};
    let text = |e: topplayer_core::Error| e.to_string();
    let player = Player::new(&[("vo", "null"), ("ao", "null"), ("config", "no"), ("hwdec", "no"), ("cache", "yes"), ("stream-record", &out.to_string_lossy())]).map_err(text)?;
    player.command(&["loadfile", path]).map_err(text)?;
    let start = Instant::now();
    let mut playing = false;
    while start.elapsed() < length {
        for event in player.events() {
            match event {
                Event::FileLoaded => playing = true,
                Event::EndFile(Some(e)) => return Err(e),
                Event::EndFile(None) if playing => return Ok(()),
                _ => {}
            }
        }
        if !playing && start.elapsed() > Duration::from_secs(60) {
            return Err("no signal".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

impl App {
    fn gather(&self, paths: &[String]) -> (Vec<Entry>, usize) {
        let paths: Vec<String> = paths.iter().map(|p| crate::address::path_of(p)).collect();
        let whole = self.on("folder") && paths.len() == 1 && Path::new(&paths[0]).is_file();
        if whole && let Ok(full) = std::path::absolute(&paths[0]) && let Some(folder) = full.parent() {
            let all = expand(&folder.to_string_lossy());
            if let Some(at) = all.iter().position(|e| Path::new(&e.path) == full) {
                return (all, at);
            }
        }
        (paths.iter().flat_map(|p| expand(p)).collect(), 0)
    }

    /// Play these now. They replace the first list; lists the user made are left alone.
    pub fn open(&self, paths: Vec<String>) {
        let (entries, at) = self.gather(&paths);
        if entries.is_empty() {
            return self.say(tr("Nothing to play there"));
        }
        {
            let mut s = self.state.borrow_mut();
            s.lists.shown = 0;
            s.lists.playing = s.lists.playing.filter(|p| p.0 != 0);
            s.lists.all[0].entries = entries;
            s.played.clear();
            s.lists.save();
        }
        self.play(at);
    }

    /// Put these at the end of the shown list.
    pub fn add(&self, paths: Vec<String>) {
        let (entries, _) = self.gather(&paths);
        let count = entries.len();
        {
            let mut s = self.state.borrow_mut();
            let shown = s.lists.shown;
            s.lists.all[shown].entries.extend(entries);
            s.lists.save();
        }
        self.show_list();
        self.say(trf("Added {}", &[&count.to_string()]));
    }

    /// Files dragged onto the window, at `x` from the left.
    pub fn dropped(&self, files: Vec<String>, x: f32) {
        let is_sub = |f: &String| Path::new(f).extension().is_some_and(|e| SUBTITLES.contains(&e.to_string_lossy().to_lowercase().as_str()));
        let (subs, rest): (Vec<_>, Vec<_>) = files.into_iter().partition(is_sub);
        let Some(ui) = self.ui.upgrade() else { return };
        if !rest.is_empty() {
            if ui.get_show_list() && x > ui.get_video_w() && !ui.get_full() { self.add(rest) } else { self.open(rest) }
        } else if ui.get_has_file() {
            for f in &subs {
                self.run(&["sub-add", f]);
            }
            if !subs.is_empty() {
                self.say(tr("Subtitles loaded"));
            }
        }
    }

    pub fn play(&self, index: usize) {
        let shown = self.state.borrow().lists.shown;
        self.play_at(shown, index);
    }

    pub fn play_at(&self, list: usize, index: usize) {
        let Some(entry) = self.state.borrow().lists.all.get(list).and_then(|l| l.entries.get(index).cloned()) else { return };
        if entry.is_folder() {
            return self.browse(entry.path, Some(list));
        }
        self.remember();
        self.state.borrow_mut().lists.playing = Some((list, index));
        self.load(&entry.path);
        self.show_list();
    }

    fn load(&self, path: &str) {
        self.set("pause", "no");
        // Both would fail or cover the picture of the next file.
        self.player.set("lavfi-complex", "").ok();
        self.player.set("audio-files", "").ok();
        let menu = path.starts_with("dvd://menu") || path.starts_with("bd://menu");
        self.player.set("disc-menu", if menu { "yes" } else { "no" }).ok();
        let (kind, folder) = match path.split_once("://") {
            Some((kind @ ("dvd" | "bd"), rest)) => (kind, rest.split_once('/').map(|r| r.1).filter(|f| !f.is_empty())),
            _ => ("", None),
        };
        if let Some(folder) = folder {
            self.player.set(if kind == "dvd" { "dvd-device" } else { "bluray-device" }, folder).ok();
            let title = path.split("://").nth(1).and_then(|r| r.split('/').next()).filter(|_| !menu).unwrap_or("");
            return self.run(&["loadfile", &format!("{kind}://{title}")]);
        }
        if !menu {
            self.state.borrow_mut().loading = path.to_string();
        }
        self.run(&["loadfile", &if menu { format!("{kind}://") } else { path.to_string() }]);
    }

    /// mpv turns files down when it is not quite sure what they are, such as music of old computers.
    /// Let it take its best guess, once.
    pub fn load_anyway(&self, error: &str) -> bool {
        let path = std::mem::take(&mut self.state.borrow_mut().loading);
        // Anything else would come out as noise.
        if !crate::lists::is_media(&path) || error != "unrecognized file format" {
            return false;
        }
        self.player.command(&["loadfile", &path, "replace", "-1", "demuxer-lavf-probescore=1"]).is_ok()
    }

    /// Show a network folder in the list. Its folders open in place.
    pub fn browse(&self, address: String, list: Option<usize>) {
        self.say(tr("Opening the folder…"));
        std::thread::spawn(move || {
            let found = crate::online::folder(&address);
            later(move |a| match found {
                Err(e) => a.say(trf("Could not open the folder: {}", &[&e])),
                Ok(entries) => {
                    {
                        let mut s = a.state.borrow_mut();
                        let list = list.filter(|l| *l < s.lists.all.len()).unwrap_or_else(|| {
                            let host = address.split("://").nth(1).and_then(|r| r.split('/').next()).map_or("", |h| h.rsplit('@').next().unwrap_or(h));
                            s.lists.create(host);
                            s.lists.all.len() - 1
                        });
                        s.lists.playing = s.lists.playing.filter(|p| p.0 != list);
                        s.lists.all[list].entries = entries;
                        s.lists.shown = list;
                        s.lists.save();
                    }
                    a.say("");
                    a.show_list();
                    if let Some(ui) = a.ui.upgrade() {
                        ui.set_show_list(true);
                    }
                }
            });
        });
    }

    /// The next file to play: honors shuffle and repeat. `by` is 1 or -1.
    pub fn step(&self, by: isize) -> bool {
        let next = {
            let mut s = self.state.borrow_mut();
            let Some((list, current)) = s.lists.playing else { return false };
            let len = s.lists.all[list].entries.len();
            let wrap = s.store.get("repeat") == "all";
            let shuffle = s.store.get("shuffle") == "yes";
            let next = if shuffle && by > 0 {
                s.played.push(current);
                let mut left: Vec<usize> = (0..len).filter(|i| !s.played.contains(i)).collect();
                if left.is_empty() && wrap {
                    s.played.clear();
                    left = (0..len).filter(|i| *i != current || len == 1).collect();
                }
                (!left.is_empty()).then(|| left[crate::random() as usize % left.len()])
            } else if shuffle && let Some(back) = s.played.pop() {
                Some(back)
            } else {
                match current.checked_add_signed(by).filter(|n| *n < len) {
                    None if wrap && len > 0 => Some(if by > 0 { 0 } else { len - 1 }),
                    other => other,
                }
            };
            next.map(|n| (list, n))
        };
        if let Some((l, i)) = next {
            self.play_at(l, i);
        }
        next.is_some()
    }

    /// A file played to its end.
    pub fn finished(&self) {
        if self.opt("repeat") == "one" {
            self.run(&["seek", "0", "absolute"]);
            self.set("pause", "no");
            return;
        }
        if self.on("autoplay") && self.step(1) {
            return;
        }
        match self.opt("at-end").as_str() {
            "stop" => self.run(&["stop"]),
            "quit" => {
                slint::quit_event_loop().ok();
            }
            "sleep" => self.state.borrow_mut().power = Some((Instant::now() + Duration::from_secs(20), "suspend")),
            "poweroff" => self.state.borrow_mut().power = Some((Instant::now() + Duration::from_secs(20), "poweroff")),
            _ => {}
        }
    }

    pub fn show_list(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = self.state.borrow();
        let shapes = projections();
        let items = s.lists.entries().iter().enumerate().filter(|(_, e)| s.filter.is_empty() || e.name().to_lowercase().contains(&s.filter)).map(|(i, e)| {
            let guess = from_name(&e.path, None);
            let mut meta = if e.is_folder() { tr("Folder") } else if e.path.contains("://") { tr("Link") } else { Path::new(&e.path).extension().map_or(String::new(), |x| x.to_string_lossy().to_uppercase()) };
            if e.seconds > 0.0 {
                meta += &format!(", {}", clock(e.seconds));
            }
            if let Some((name, _)) = shapes.iter().find(|(_, p)| *p == guess.projection && p.is_vr()) {
                meta += &format!(", VR {name}");
            }
            if guess.layout != Layout::Mono {
                meta += ", 3D";
            }
            PlayItem { name: e.name().into(), meta: meta.into(), current: s.lists.playing == Some((s.lists.shown, i)), index: i as i32 }
        });
        ui.set_items(model(items.collect()));
        ui.set_list_names(model(s.lists.all.iter().map(|l| tr(&l.name).into()).collect()));
        ui.set_list_shown(s.lists.shown as i32);
    }

    /// Change the lists, then save and show them.
    fn edit_lists(&self, f: impl FnOnce(&mut crate::lists::Lists)) {
        {
            let mut s = self.state.borrow_mut();
            f(&mut s.lists);
            s.played.clear();
            s.lists.save();
        }
        self.show_list();
    }

    /// The playlist menu, for the entry that was right-clicked.
    pub fn list_choices(&self) -> Vec<Item> {
        let s = self.state.borrow();
        let chosen = s.item.and_then(|i| Some((i, s.lists.entries().get(i)?.clone())));
        let many = s.lists.all.len() > 1;
        drop(s);
        let mut out = Vec::new();
        if let Some((i, entry)) = chosen {
            out.push(item("Play", "", false, move |a: &Rc<App>| a.play(i)));
            for (name, by) in [("Move up", -1), ("Move down", 1)] {
                out.push(item(name, "", false, move |a: &Rc<App>| {
                    a.edit_lists(|l| {
                        l.shift(i, by);
                    });
                    let at = i.saturating_add_signed(by).min(a.state.borrow().lists.entries().len().saturating_sub(1));
                    a.state.borrow_mut().item = Some(at);
                }));
            }
            out.push(item("Remove", "", false, move |a: &Rc<App>| {
                a.edit_lists(|l| l.remove(i));
                a.state.borrow_mut().item = None;
            }));
            let path = entry.path.clone();
            out.push(item("Record at a set time…", "", false, move |a: &Rc<App>| a.ask(Ask::Record(entry.path.clone(), entry.name()))));
            if !path.contains("://") {
                out.push(item("Show in its folder", "", false, move |a: &Rc<App>| {
                    if let Some(folder) = Path::new(&path).parent().filter(|_| a.shot_path.is_none()) {
                        crate::system::open_outside(folder);
                    }
                }));
            }
        }
        for (name, by) in [("Sort by name", Sort::Name), ("Sort by folder", Sort::Folder), ("Sort by length", Sort::Length), ("Reverse the order", Sort::Reverse), ("Mix the order", Sort::Random)] {
            out.push(item(name, "", false, move |a: &Rc<App>| a.edit_lists(|l| l.sort(by))));
        }
        out.push(item("Remove missing files", "", false, |a: &Rc<App>| a.edit_lists(|l| l.keep(|e| e.path.contains("://") || Path::new(&e.path).exists()))));
        out.push(item("Clear this list", "", false, |a: &Rc<App>| a.edit_lists(|l| l.keep(|_| false))));
        out.push(item("New list…", "", false, |a: &Rc<App>| a.ask(Ask::NewList)));
        out.push(item("Rename this list…", "", false, |a: &Rc<App>| a.ask(Ask::RenameList)));
        if many {
            out.push(item("Delete this list", "", false, |a: &Rc<App>| a.edit_lists(|l| l.delete_shown())));
        }
        out.push(item("Save this list as a file…", "", false, |a: &Rc<App>| {
            let (name, text) = {
                let s = a.state.borrow();
                (s.lists.all[s.lists.shown].name.clone(), crate::lists::to_m3u(s.lists.entries()))
            };
            a.save_file("Save the playlist", format!("{name}.m3u8"), move |a, file| a.say(std::fs::write(&file, &text).map_or_else(|e| e.to_string(), |()| trf("Saved {}", &[&file.display().to_string()]))));
        }));
        out
    }

    pub fn pick_list(&self, i: usize) {
        self.edit_lists(|l| l.shown = i.min(l.all.len() - 1));
    }

    pub fn new_list(&self, name: &str) {
        self.edit_lists(|l| l.create(name));
    }

    pub fn rename_list(&self, name: &str) {
        self.edit_lists(|l| {
            let shown = l.shown;
            l.all[shown].name = name.into();
        });
    }

    /// Keep what loading a file taught us: its length, and the name of a web video.
    pub fn learn(&self) {
        let (seconds, title) = (self.player.number("duration").unwrap_or(0.0), self.player.get("media-title").unwrap_or_default());
        let mut s = self.state.borrow_mut();
        let Some((l, i)) = s.lists.playing else { return };
        let Some(e) = s.lists.all.get_mut(l).and_then(|l| l.entries.get_mut(i)) else { return };
        let before = e.clone();
        e.seconds = seconds;
        if e.title.is_empty() && e.path.starts_with("http") && !title.is_empty() {
            e.title = title;
        }
        if *e != before {
            s.lists.save();
        }
        drop(s);
        self.show_list();
    }

    pub fn tv_choices(&self) -> Vec<Item> {
        if !cfg!(target_os = "linux") {
            return vec![item("TV cards work on Linux only", "", false, |_: &Rc<App>| {})];
        }
        let own = self.opt("channels");
        let home = crate::system::home().to_string_lossy().into_owned();
        let files = if own.is_empty() { vec![format!("{home}/.config/mpv/channels.conf"), format!("{home}/.mpv/channels.conf")] } else { vec![own] };
        let found = files.iter().find_map(|f| Some((f.clone(), std::fs::read_to_string(f).ok()?)));
        let Some((file, text)) = found else {
            return vec![item("Choose a channel file…", "", false, |a: &Rc<App>| {
                a.pick_files("Open a channel list", false, |a, files| a.set_opt("channels", &files[0]));
            })];
        };
        channels(&text).into_iter().map(|name| {
            let file = file.clone();
            item(name.clone(), "", false, move |a: &Rc<App>| {
                a.player.set("dvbin-file", &file).ok();
                a.open(vec![format!("dvb://{name}")]);
            })
        }).collect()
    }

    // Timed recordings

    pub fn plan(&self, path: String, title: String, when: &str) {
        let Some((start, minutes)) = parse_when(when).and_then(|(h, m, long)| Some((next_time(h, m)?, long))) else {
            return self.say(tr("Write it like 21:30 for 60"));
        };
        {
            let mut s = self.state.borrow_mut();
            s.history.timers.push(Timer { path, title, start, minutes });
            s.history.save();
        }
        self.say(tr("Planned. Leave TopPlayer open until then"));
    }

    pub fn timer_choices(&self) -> Vec<Item> {
        let timers = self.state.borrow().history.timers.clone();
        timers.into_iter().map(|t| {
            let at = Local.timestamp_opt(t.start, 0).earliest().map_or(String::new(), |d| d.format("%d.%m %H:%M").to_string());
            item(trf("Cancel: {}", &[&t.title]), at, false, move |a: &Rc<App>| {
                let mut s = a.state.borrow_mut();
                s.history.timers.retain(|x| *x != t);
                s.history.save();
            })
        }).collect()
    }

    /// Start recordings whose time has come. One that began while we were closed records the rest.
    pub fn check_timers(&self) {
        let now = Local::now().timestamp();
        if self.state.borrow().history.timers.iter().all(|t| t.start > now) {
            return;
        }
        let due: Vec<Timer> = {
            let mut s = self.state.borrow_mut();
            let (due, later) = std::mem::take(&mut s.history.timers).into_iter().partition(|t| t.start <= now);
            s.history.timers = later;
            s.history.save();
            due
        };
        for t in due {
            let left = t.start + i64::from(t.minutes) * 60 - now;
            if left <= 0 {
                self.say(trf("Missed a recording: {}", &[&t.title]));
                continue;
            }
            self.record_now(t.path, &t.title, Duration::from_secs(left as u64));
        }
    }

    pub fn record_now(&self, path: String, title: &str, length: Duration) {
        let stamp = Local::now().format("%Y-%m-%d %H.%M");
        let out: PathBuf = self.capture_folder().join(format!("{} {stamp}.mkv", crate::system::file_name(&title)));
        self.say(trf("Recording {}", &[title]));
        std::thread::spawn(move || {
            let result = record(&path, length, &out);
            later(move |a| a.say(match result {
                Ok(()) => trf("Saved {}", &[&out.display().to_string()]),
                Err(e) => trf("The recording failed: {}", &[&e]),
            }));
        });
    }

    pub fn playing_title(&self) -> String {
        let path = self.playing_path();
        let s = self.state.borrow();
        s.lists.current().map_or_else(|| title_of(&path), Entry::name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_channels() {
        assert_eq!(parse_when("21:30 for 60"), Some((21, 30, 60)));
        assert_eq!(parse_when("7:05 90 minutes"), Some((7, 5, 90)));
        assert_eq!(parse_when("25:00 for 10"), None);
        assert_eq!(parse_when("21:30"), None);
        let wait = next_time(12, 0).unwrap() - Local::now().timestamp();
        assert!(wait > 0 && wait <= 25 * 3600);
        assert_eq!(channels("# x\nOne HD;Provider:474000:C:x\nTwo:1:2\n:group\n"), ["One HD", "Two"]);
    }

    #[test]
    #[cfg_attr(whole, ignore = "the test program has no ffmpeg inside")]
    fn records() {
        let out = std::env::temp_dir().join(format!("topplayer-rec-{}.mkv", std::process::id()));
        let source = std::env::temp_dir().join(format!("topplayer-src-{}.mkv", std::process::id()));
        crate::online::ffmpeg(&["-f", "lavfi", "-i", "testsrc=s=320x180:r=25:d=3", "-c:v", "libx264", "-g", "10", &source.to_string_lossy()]).unwrap();
        record(&source.to_string_lossy(), Duration::from_secs(30), &out).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 1000);
        assert!(record("/no/such/file.mkv", Duration::from_secs(5), &out).is_err());
        (std::fs::remove_file(out).ok(), std::fs::remove_file(source).ok());
    }
}
