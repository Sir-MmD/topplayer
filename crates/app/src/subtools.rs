//! The subtitle tools window: edit lines, search online, translate, and write from speech.

use crate::lang::{tr, trf};
use crate::online::{self, Found};
use crate::subs::{self, Line};
use crate::{App, SubFound, SubLine, later, model, title_of};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Default)]
pub struct Editor {
    lines: Vec<Line>,
    /// Lines that match the search, by place in `lines`.
    shown: Vec<usize>,
    filter: String,
    picked: Option<usize>,
    undo: Vec<Vec<Line>>,
    /// Two points pressed with "This line is now": where the line was and where it belongs.
    anchor: Option<(f64, f64)>,
    source: String,
    found: Vec<Found>,
    /// The track in the player that shows the edited lines.
    track: Option<String>,
}

const SITE: &str = "https://api.opensubtitles.com/api/v1";

impl App {
    pub fn open_subtools(self: &Rc<Self>) {
        let w = &self.subtools;
        if w.get_film().is_empty() || self.editor.borrow().lines.is_empty() {
            w.set_film(title_of(&self.state.borrow().playing_file).replace(['.', '_'], " ").into());
        }
        w.set_languages(self.opt("sub-languages").into());
        w.set_target(self.opt("translate-to").into());
        w.set_model(self.model_note().into());
        w.show().ok();
        crate::desktop::show_icon(w.as_weak());
        if self.editor.borrow().lines.is_empty() && self.subtitle_source().is_some() {
            self.subtool("load");
        }
        self.show_lines();
    }

    fn model_file(&self) -> PathBuf {
        self.data.join("models").join(format!("ggml-{}.bin", self.opt("speech-model")))
    }

    fn model_note(&self) -> String {
        format!("{} ({})", self.opt("speech-model"), tr(if self.model_file().is_file() { "ready" } else { "not here yet" }))
    }

    fn show_lines(&self) {
        let e = self.editor.borrow();
        let w = &self.subtools;
        let rows = e.shown.iter().map(|i| &e.lines[*i]).map(|l| SubLine { start: subs::show_time(l.start).into(), end: subs::show_time(l.end).into(), text: subs::plain(&l.text).replace('\n', " / ").into() });
        w.set_lines(model(rows.collect()));
        w.set_count(e.lines.len() as i32);
        w.set_source(if e.lines.is_empty() { tr("No subtitles open") } else { e.source.clone() }.into());
        w.set_picked(e.picked.and_then(|p| e.shown.iter().position(|i| *i == p)).map_or(-1, |p| p as i32));
        if let Some(l) = e.picked.and_then(|p| e.lines.get(p)) {
            w.set_from(subs::show_time(l.start).into());
            w.set_until(subs::show_time(l.end).into());
            w.set_text(l.text.as_str().into());
        }
    }

    fn filter_lines(e: &mut Editor) {
        let find = e.filter.to_lowercase();
        e.shown = (0..e.lines.len()).filter(|i| find.is_empty() || e.lines[*i].text.to_lowercase().contains(&find)).collect();
        e.picked = e.picked.filter(|p| *p < e.lines.len());
    }

    pub fn search_lines(&self, text: &str) {
        {
            let mut e = self.editor.borrow_mut();
            e.filter = text.into();
            Self::filter_lines(&mut e);
        }
        self.show_lines();
    }

    pub fn pick_line(&self, row: usize) {
        let start = {
            let mut e = self.editor.borrow_mut();
            let Some(i) = e.shown.get(row).copied() else { return };
            e.picked = Some(i);
            e.lines[i].start
        };
        self.show_lines();
        self.run(&["seek", &(start + 0.01).to_string(), "absolute+exact"]);
    }

    /// Change the lines, remember the old ones for undo, and show the result in the player.
    fn edit(&self, f: impl FnOnce(&mut Vec<Line>, Option<usize>) -> Option<usize>) {
        {
            let mut e = self.editor.borrow_mut();
            let old = e.lines.clone();
            let picked = e.picked;
            e.picked = f(&mut e.lines, picked);
            if e.lines != old {
                e.undo.push(old);
                if e.undo.len() > 50 {
                    e.undo.remove(0);
                }
            }
            Self::filter_lines(&mut e);
        }
        self.preview_lines();
        self.show_lines();
    }

    /// Show the edited lines over the video, through a file the player can reload.
    fn preview_lines(&self) {
        let text = subs::to_srt(&self.editor.borrow().lines);
        let file = std::env::temp_dir().join(format!("topplayer-edit-{}.srt", std::process::id()));
        if std::fs::write(&file, text).is_err() || self.player.flag("idle-active") {
            return;
        }
        let known = self.editor.borrow().track.clone();
        if known.is_none_or(|id| self.player.command(&["sub-reload", &id]).is_err()) {
            self.run(&["sub-add", &file.to_string_lossy(), "select", &tr("Edited")]);
            self.editor.borrow_mut().track = self.player.get("sid").filter(|s| s != "no");
        }
    }

    /// A new file is playing, so the edited track is gone from the player.
    pub fn forget_edit_track(&self) {
        self.editor.borrow_mut().track = None;
    }

    pub fn set_lines(&self, lines: Vec<Line>, source: String) {
        {
            let mut e = self.editor.borrow_mut();
            let old = std::mem::replace(&mut e.lines, lines);
            if !old.is_empty() {
                e.undo.push(old);
            }
            (e.source, e.picked, e.anchor) = (source, None, None);
            Self::filter_lines(&mut e);
        }
        self.show_lines();
    }

    fn status(&self, text: impl Into<slint::SharedString>, busy: bool) {
        self.subtools.set_status(tr(&text.into() as &slint::SharedString).into());
        self.subtools.set_busy(busy);
    }

    /// Work away from the window and bring the result back to it.
    fn sub_job<T: Send + 'static>(&self, label: &str, work: impl FnOnce() -> Result<T, String> + Send + 'static, done: impl FnOnce(&Rc<App>, T) + Send + 'static) {
        self.status(tr(label), true);
        std::thread::spawn(move || {
            let result = work();
            later(move |a| match result {
                Ok(value) => {
                    a.status("", false);
                    done(a, value);
                }
                Err(e) => a.status(trf("That did not work: {}", &[&e]), false),
            });
        });
    }

    pub fn use_found(&self, row: usize) {
        let Some((id, name)) = self.editor.borrow().found.get(row).map(|f| (f.id, f.name.clone())) else { return };
        let (address, key) = (self.site(), self.opt("opensubtitles-key"));
        self.sub_job("Downloading…", move || {
            let text = online::fetch_subtitle(&address, &key, id)?;
            // Sites also send ASS and others, which ffmpeg turns into lines.
            let file = std::env::temp_dir().join(format!("topplayer-download-{}", std::process::id()));
            std::fs::write(&file, text).map_err(|e| e.to_string())?;
            let lines = online::read_lines(&file.to_string_lossy(), 0, "");
            std::fs::remove_file(file).ok();
            lines
        }, move |a, lines| {
            a.set_lines(lines, name);
            a.preview_lines();
            a.status(tr("Loaded. Save it from the Lines page to keep it"), false);
        });
    }

    fn site(&self) -> String {
        std::env::var("TOPPLAYER_SUBTITLE_SITE").unwrap_or_else(|_| SITE.into())
    }

    pub fn subtool(self: &Rc<Self>, id: &str) {
        let w = &self.subtools;
        let now = self.player.number("time-pos").unwrap_or(0.0);
        let by = || w.get_shift().trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
        match id {
            "load" => {
                let Some((file, track, _)) = self.subtitle_source() else { return self.status(tr("The video has no chosen text subtitles"), false) };
                let encoding = self.opt("mpv.sub-codepage");
                let name = title_of(&file);
                self.sub_job("Reading…", move || online::read_lines(&file, track, &encoding), move |a, lines| a.set_lines(lines, name));
            }
            "open" => self.pick_files("Open subtitles", false, |a, files| {
                let (file, encoding) = (files[0].clone(), a.opt("mpv.sub-codepage"));
                let name = title_of(&file);
                a.sub_job("Reading…", move || online::read_lines(&file, 0, &encoding), move |a, lines| {
                    a.set_lines(lines, name);
                    a.preview_lines();
                });
            }),
            "merge" => self.pick_files("Merge with subtitles", false, |a, files| {
                let (file, encoding) = (files[0].clone(), a.opt("mpv.sub-codepage"));
                a.sub_job("Reading…", move || online::read_lines(&file, 0, &encoding), |a, more| a.edit(|l, _| { *l = subs::merge(l, &more); None }));
            }),
            "save" => {
                let lines = self.editor.borrow().lines.clone();
                let name = format!("{}.srt", title_of(&self.state.borrow().playing_file));
                self.save_file("Save subtitles", name, move |a, file| {
                    let result = save(&lines, &file);
                    a.status(result.map_or_else(|e| trf("That did not work: {}", &[&e]), |()| trf("Saved {}", &[&file.display().to_string()])), false);
                });
            }
            "apply" => {
                let (start, end, text) = (subs::seconds(&w.get_from()), subs::seconds(&w.get_until()), w.get_text().to_string());
                let (Some(start), Some(end)) = (start, end) else { return self.status(tr("Write times like 0:01:02.50"), false) };
                self.edit(|l, p| {
                    if let Some(line) = p.and_then(|p| l.get_mut(p)) {
                        *line = Line { start, end: end.max(start), text };
                    }
                    p
                });
                self.status("", false);
            }
            "start-now" => w.set_from(subs::show_time(now).into()),
            "end-now" => w.set_until(subs::show_time(now).into()),
            "add" => self.edit(|l, _| {
                let at = l.partition_point(|x| x.start <= now);
                l.insert(at, Line { start: now, end: now + 2.0, text: tr("New line") });
                Some(at)
            }),
            "delete" => self.edit(|l, p| {
                if let Some(p) = p.filter(|p| *p < l.len()) {
                    l.remove(p);
                }
                p.filter(|p| *p < l.len())
            }),
            "shift-all" => self.edit(|l, p| { subs::shift(l, 0, by()); p }),
            "shift-rest" => self.edit(|l, p| { subs::shift(l, p.unwrap_or(0), by()); p }),
            "line-now" => {
                let (anchor, was) = {
                    let e = self.editor.borrow();
                    let Some(l) = e.picked.and_then(|p| e.lines.get(p)) else { return };
                    (e.anchor, l.start)
                };
                match anchor {
                    // The second point, far enough from the first, corrects the drift between them.
                    Some(first) if (was - first.1).abs() > 60.0 => {
                        self.edit(|l, p| {
                            let f = subs::stretch((first.1, first.1), (was, now));
                            l.iter_mut().for_each(|x| (x.start, x.end) = (f(x.start), f(x.end)));
                            p
                        });
                        self.status(tr("Drift corrected"), false);
                    }
                    _ => {
                        self.edit(|l, p| { subs::shift(l, 0, now - was); p });
                        self.status(tr("Moved. Do the same on a late line if they still drift"), false);
                    }
                }
                self.editor.borrow_mut().anchor = Some((was, now));
            }
            "undo" => {
                let old = self.editor.borrow_mut().undo.pop();
                if let Some(old) = old {
                    self.editor.borrow_mut().lines = old;
                    Self::filter_lines(&mut self.editor.borrow_mut());
                    self.preview_lines();
                    self.show_lines();
                }
            }
            "find" => {
                let (address, key, name, languages) = (self.site(), self.opt("opensubtitles-key"), w.get_film().to_string(), w.get_languages().to_string());
                self.set_opt("sub-languages", &languages);
                let file = self.state.borrow().playing_file.clone();
                self.sub_job("Searching…", move || {
                    let hash = online::fingerprint(file.as_ref()).ok();
                    online::find_subtitles(&address, &key, &languages, &name, hash)
                }, |a, found| {
                    let rows = found.iter().map(|f| SubFound { name: f.name.as_str().into(), note: format!("{}, {}{}", f.language.to_uppercase(), trf("{} downloads", &[&f.downloads.to_string()]), if f.exact { format!(", {}", tr("made for this file")) } else { String::new() }).into(), exact: f.exact });
                    a.subtools.set_found(model(rows.collect()));
                    if found.is_empty() {
                        a.status(tr("Nothing found"), false);
                    }
                    a.editor.borrow_mut().found = found;
                });
            }
            "translate" | "translate-both" => {
                let both = id == "translate-both";
                let to = w.get_target().trim().to_string();
                self.set_opt("translate-to", &to);
                let (service, address, key) = (self.opt("translate-service"), self.opt("translate-address"), self.opt("translate-key"));
                let (lines, name) = { let e = self.editor.borrow(); (e.lines.clone(), e.source.clone()) };
                self.sub_job("Translating…", move || {
                    let new = online::translate(&lines, &service, &address, &key, &to)?;
                    Ok(if both { lines.iter().zip(new).map(|(a, b)| Line { text: format!("{}\n{}", a.text, b.text), ..b }).collect() } else { new })
                }, move |a, lines| {
                    a.set_lines(lines, format!("{name} ({})", tr("translated")));
                    a.preview_lines();
                    a.subtools.set_page(0);
                });
            }
            "get-model" => {
                let (name, file) = (self.opt("speech-model"), self.model_file());
                self.sub_job("Downloading the speech model…", move || online::get_model(&name, &file), |a, ()| a.subtools.set_model(a.model_note().into()));
            }
            "listen" | "listen-english" => {
                let file = self.state.borrow().playing_file.clone();
                if file.is_empty() || file.contains("://") {
                    return self.status(tr("This works with files on this computer"), false);
                }
                let (program, model_file, track, english) = (self.opt("speech-program"), self.model_file(), self.track_place("audio"), id == "listen-english");
                let language = w.get_spoken().trim().to_string();
                let name = title_of(&file);
                self.sub_job("Listening. This can take a while…", move || online::listen(&program, &model_file, &file, track, &language, english), move |a, lines| {
                    a.set_lines(lines, name);
                    a.preview_lines();
                    a.subtools.set_page(0);
                });
            }
            _ => {}
        }
    }

    /// For tests: the lines as text.
    pub fn lines_text(&self) -> String {
        subs::to_srt(&self.editor.borrow().lines)
    }
}

/// Write in the format the file name asks for.
fn save(lines: &[Line], file: &std::path::Path) -> Result<(), String> {
    let kind = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match kind.as_str() {
        "vtt" => std::fs::write(file, subs::to_vtt(lines)).map_err(|e| e.to_string()),
        "ass" | "ssa" => online::run("ffmpeg", &["-v", "error", "-y", "-f", "srt", "-i", "-", &file.to_string_lossy()], Some(subs::to_srt(lines).as_bytes())).map(|_| ()),
        _ => std::fs::write(file, subs::to_srt(lines)).map_err(|e| e.to_string()),
    }
}
