//! Saving things out of a video: clips, animations, sound, frames and text.

use crate::lang::{tr, trf};
use crate::online::ffmpeg;
use crate::{App, clock, later, title_of};
use std::cell::RefCell;
use std::path::PathBuf;

thread_local!(static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) });

/// Put something on the clipboard. The handle stays open, since the content goes away with it.
fn copy(f: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> Result<(), String> {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        c.as_mut().map_or(Ok(()), f).map_err(|e| e.to_string())
    })
}

impl App {
    /// Do slow work away from the window, then show its message.
    pub fn job(&self, label: &str, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
        self.say(tr(label));
        std::thread::spawn(move || {
            let text = work().unwrap_or_else(|e| trf("That did not work: {}", &[&e]));
            later(move |a| a.say(text));
        });
    }

    fn local_file(&self) -> Option<String> {
        let file = self.state.borrow().playing_file.clone();
        (!file.is_empty() && !file.contains("://")).then_some(file)
    }

    /// The marked section, or `None` with a hint when there is none.
    fn section(&self) -> Option<(f64, f64)> {
        match (self.player.number("ab-loop-a"), self.player.number("ab-loop-b")) {
            (Some(a), Some(b)) if (b - a).abs() > 0.05 => Some((a.min(b), a.max(b))),
            _ => {
                self.say(tr("Mark a section first: B at its start and again at its end"));
                None
            }
        }
    }

    fn out_name(&self, file: &str, note: &str, ending: &str) -> PathBuf {
        let base = self.capture_folder().join(format!("{}{note}", crate::system::file_name(&title_of(file))));
        (1..).map(|n| PathBuf::from(format!("{}{}.{ending}", base.display(), if n == 1 { String::new() } else { format!(" ({n})") }))).find(|p| !p.exists()).unwrap_or(base)
    }

    pub fn save_clip(&self, kind: &'static str) {
        let Some(file) = self.local_file() else { return self.say(tr("This works with files on this computer")) };
        let Some((a, b)) = self.section() else { return };
        let ending = match kind { "gif" => "gif", "mp4" => "mp4", _ => "mkv" };
        let out = self.out_name(&file, &format!(" {}-{}", clock(a).replace(':', "."), clock(b).replace(':', ".")), ending);
        let (from, long) = (format!("{a:.3}"), format!("{:.3}", b - a));
        self.job("Saving the clip…", move || {
            let path = out.to_string_lossy().into_owned();
            let head = ["-ss", &from, "-i", &file, "-t", &long];
            let tail: &[&str] = match kind {
                "gif" => &["-vf", "fps=12,scale='min(640,iw)':-2:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse", "-an", &path],
                "mp4" => &["-map", "0:v:0", "-map", "0:a?", "-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", &path],
                _ => &["-map", "0:v?", "-map", "0:a?", "-c", "copy", "-avoid_negative_ts", "make_zero", &path],
            };
            ffmpeg(&[&head, tail].concat())?;
            Ok(trf("Saved {}", &[&path]))
        });
    }

    /// Save the sound track that is playing: the marked section, or all of it.
    pub fn save_sound(&self, mp3: bool) {
        let Some(file) = self.local_file() else { return self.say(tr("This works with files on this computer")) };
        let track = self.track_place("audio");
        let out = self.out_name(&file, " sound", if mp3 { "mp3" } else { "mka" });
        let mut args: Vec<String> = ["-i".into(), file, "-map".into(), format!("0:a:{track}"), "-vn".into()].into();
        // After the input, so the cut follows the sound and not the nearest full picture.
        if let (Some(a), Some(b)) = (self.player.number("ab-loop-a"), self.player.number("ab-loop-b")) {
            args.extend(["-ss".into(), a.min(b).to_string(), "-t".into(), (a - b).abs().to_string()]);
        }
        args.extend(if mp3 { ["-c:a", "libmp3lame", "-q:a", "2"].map(String::from).to_vec() } else { ["-c", "copy"].map(String::from).to_vec() });
        self.job("Saving the sound…", move || {
            args.push(out.to_string_lossy().into_owned());
            ffmpeg(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
            Ok(trf("Saved {}", &[&out.display().to_string()]))
        });
    }

    /// Which track of its kind is on, counted from 0 inside the file.
    pub fn track_place(&self, kind: &str) -> usize {
        self.tracks(kind).iter().position(|t| t.2).unwrap_or(0)
    }

    pub fn copy_frame(&self) {
        let file = std::env::temp_dir().join(format!("topplayer-frame-{}.png", std::process::id()));
        self.run(&["screenshot-to-file", &file.to_string_lossy(), "subtitles"]);
        let result = image::open(&file).map_err(|e| e.to_string()).and_then(|p| {
            let p = p.to_rgba8();
            copy(|c| c.set_image(arboard::ImageData { width: p.width() as usize, height: p.height() as usize, bytes: p.into_raw().into() }))
        });
        std::fs::remove_file(file).ok();
        self.say(result.map_or_else(|e| trf("That did not work: {}", &[&e]), |()| tr("Frame copied")));
    }

    pub fn copy_text(&self) {
        let text = self.player.get("sub-text").unwrap_or_default();
        if text.is_empty() {
            return self.say(tr("No subtitle on screen"));
        }
        self.say(copy(|c| c.set_text(text)).map_or_else(|e| trf("That did not work: {}", &[&e]), |()| tr("Subtitle text copied")));
    }

    /// Write the subtitle track with the delay and speed set now, and keep its styles.
    pub fn save_timing(&self) {
        let (delay, speed) = (self.player.number("sub-delay").unwrap_or(0.0), self.player.number("sub-speed").unwrap_or(1.0));
        let Some((file, track, codec)) = self.subtitle_source() else { return self.say(tr("Choose a subtitle track first")) };
        let ass = codec == "ass";
        let out = self.out_name(&file, "", if ass { "ass" } else { "srt" });
        self.job("Saving the subtitles…", move || {
            let map = format!("0:s:{track}");
            let text = crate::online::run("ffmpeg", &["-v", "error", "-nostdin", "-i", &file, "-map", &map, "-f", if ass { "ass" } else { "srt" }, "-"], None)?;
            let text = String::from_utf8_lossy(&text).into_owned();
            let time = |t: f64| t * speed + delay;
            let new = if ass {
                crate::subs::retime_ass(&text, time)
            } else {
                let mut lines = crate::subs::parse(&text);
                lines.iter_mut().for_each(|l| (l.start, l.end) = (time(l.start).max(0.0), time(l.end).max(0.0)));
                crate::subs::to_srt(&lines)
            };
            std::fs::write(&out, new).map_err(|e| e.to_string())?;
            Ok(trf("Saved {}", &[&out.display().to_string()]))
        });
    }

    /// The file that holds the chosen subtitle track, its place there, and its format.
    pub fn subtitle_source(&self) -> Option<(String, usize, String)> {
        let count = self.player.number("track-list/count")? as usize;
        let get = |i: usize, key: &str| self.player.get(&format!("track-list/{i}/{key}"));
        let subs: Vec<usize> = (0..count).filter(|i| get(*i, "type").as_deref() == Some("sub")).collect();
        let on = *subs.iter().find(|i| get(**i, "selected").as_deref() == Some("yes"))?;
        let codec = get(on, "codec").unwrap_or_default();
        match get(on, "external-filename") {
            // Several tracks can come from one file, as when both eyes play.
            Some(file) => {
                let same = subs.iter().filter(|i| get(**i, "external-filename").as_ref() == Some(&file)).position(|i| *i == on)?;
                Some((file, same, codec))
            }
            None => {
                let inside: Vec<_> = subs.into_iter().filter(|i| get(*i, "external").as_deref() != Some("yes")).collect();
                Some((self.local_file()?, inside.iter().position(|i| *i == on)?, codec))
            }
        }
    }
}
