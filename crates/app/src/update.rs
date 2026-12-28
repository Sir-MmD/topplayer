//! Newer releases: look for one on GitHub, download it, check it and put it in place.

use crate::lang::{tr, trf};
use crate::{App, News, later};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
const MINE: &str = env!("CARGO_PKG_VERSION");
/// Tests answer from a server of their own.
const TEST_SERVER: &str = "TOPPLAYER_UPDATES";

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    notes: String,
    /// What this computer needs, if the release has it and we can put it in place.
    file: Option<Asset>,
}

#[derive(Clone, Debug, PartialEq)]
struct Asset {
    name: String,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Looking,
    Newest,
    Found,
    Loading(f32),
    /// Downloaded and checked. It waits for the player to close.
    Ready(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub struct Update {
    stage: Stage,
    release: Option<Release>,
    stop: Arc<AtomicBool>,
    /// Start again once the window is closed.
    restart: bool,
}

/// The end of the name of the file that replaces this program. Other builds only get the web page.
fn wanted() -> Option<String> {
    let arch = std::env::consts::ARCH;
    if cfg!(windows) {
        Some(format!("-windows-{arch}-setup.exe"))
    } else if cfg!(all(whole, target_os = "linux")) {
        Some(format!("-linux-{arch}"))
    } else {
        None
    }
}

/// Is version `a` newer than `b`?
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split(['-', '+']).next().unwrap_or("").split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u64>>();
    parts(a) > parts(b)
}

/// The part of a release text that says what changed, without its markup.
fn plain(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let from = lines.iter().position(|l| l.to_lowercase().starts_with("## what's new"));
    let part = match from {
        Some(i) => lines[i + 1..].iter().take_while(|l| !l.starts_with("## ")).copied().collect(),
        None => lines,
    };
    let mut out = String::new();
    for line in part.iter().filter(|l| !l.starts_with('|')) {
        let line = line.trim_start_matches('#').trim_start();
        let line = line.strip_prefix("- ").or(line.strip_prefix("* ")).map_or(line.to_string(), |l| format!("•  {l}"));
        out += &without_links(&line.replace("**", "").replace('`', ""));
        out.push('\n');
    }
    let out = out.trim();
    out.char_indices().nth(3000).map_or(out, |(i, _)| &out[..i]).to_string()
}

/// `[text](address)` becomes `text`.
fn without_links(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some((before, name, after)) = rest.split_once('[').and_then(|(b, r)| r.split_once("](").and_then(|(n, r)| r.split_once(')').map(|(_, a)| (b, n, a)))) {
        out += before;
        out += name;
        rest = after;
    }
    out + rest
}

fn read(answer: &serde_json::Value, trusted: &str) -> Option<Release> {
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let end = wanted();
    let file = answer["assets"].as_array().into_iter().flatten().find_map(|a| {
        let asset = Asset {
            name: a["name"].as_str()?.into(),
            url: a["browser_download_url"].as_str()?.into(),
            size: a["size"].as_u64()?,
            sha256: a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase(),
        };
        let safe = asset.url.starts_with(trusted) && !asset.name.contains(['/', '\\']);
        (safe && asset.name.ends_with(end.as_deref()?)).then_some(asset)
    });
    Some(Release { version, notes: plain(answer["body"].as_str().unwrap_or("")), file })
}

fn latest() -> Result<Release, String> {
    let test = std::env::var(TEST_SERVER).ok();
    let address = test.clone().unwrap_or_else(|| format!("{}/releases/latest", PROJECT.replace("https://github.com/", "https://api.github.com/repos/")));
    let trusted = if test.is_some() { "http://127.0.0.1:".into() } else { format!("{PROJECT}/releases/download/") };
    let bytes = crate::online::curl(&address, "GET", &["Accept: application/vnd.github+json".into()], None)?;
    serde_json::from_slice(&bytes).ok().and_then(|v| read(&v, &trusted)).ok_or_else(|| tr("The answer from GitHub makes no sense"))
}

/// Where a download waits until it is used.
fn place(asset: &Asset) -> Result<PathBuf, String> {
    if cfg!(windows) {
        let folder = download_folder();
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        return Ok(folder.join(&asset.name));
    }
    // In the same folder as the program, so taking its place is a single step.
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = own.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(own.with_file_name(format!(".{name}.new")))
}

fn download_folder() -> PathBuf {
    std::env::temp_dir().join("TopPlayer update")
}

fn fetch(asset: &Asset, to: &Path, stop: &AtomicBool, progress: impl Fn(f32)) -> Result<(), String> {
    std::fs::File::create(to).map_err(|_| trf("TopPlayer may not write to {}", &[&to.parent().unwrap_or(to).to_string_lossy()]))?;
    let agent = concat!("TopPlayer v", env!("CARGO_PKG_VERSION"));
    // Gives up when almost nothing arrives for a minute.
    let mut child = crate::system::program("curl")
        .args(["-sS", "--fail", "-L", "--proto-redir", "=https", "--connect-timeout", "15", "--speed-limit", "1000", "--speed-time", "60", "-A", agent, "-o"])
        .arg(to)
        .arg(&asset.url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| trf("{} is not installed", &["curl"]))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if stop.load(Ordering::Relaxed) {
            child.kill().ok();
            child.wait().ok();
            return Err(String::new());
        }
        progress(std::fs::metadata(to).map_or(0.0, |m| m.len() as f32 / asset.size.max(1) as f32).min(1.0));
        std::thread::sleep(Duration::from_millis(150));
    };
    if !status.success() {
        let mut text = String::new();
        child.stderr.take().map(|mut e| e.read_to_string(&mut text));
        return Err(text.lines().last().unwrap_or("").trim_start_matches("curl: ").to_string());
    }
    check(to, asset)
}

fn check(file: &Path, asset: &Asset) -> Result<(), String> {
    let wrong = || tr("The download arrived damaged. Try again");
    let mut open = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let (mut sum, mut buffer, mut size) = (Sha256::new(), vec![0; 1 << 20], 0);
    loop {
        let n = open.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        size += n as u64;
        sum.update(&buffer[..n]);
    }
    let hex: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if size != asset.size || hex != asset.sha256 {
        return Err(wrong());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let own = std::env::current_exe().and_then(std::fs::metadata).map_or(0o755, |m| m.permissions().mode());
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(own | 0o500)).map_err(|e| e.to_string())?;
        // Better to notice here than after the old program is gone.
        drop(open);
        let out = crate::system::program(file).arg("--version").stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if !out.stdout.starts_with(b"TopPlayer ") {
            return Err(tr("The new version does not start on this computer"));
        }
    }
    Ok(())
}

/// Start the installer. Windows asks for permission first.
#[cfg(windows)]
fn run_setup(file: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (file, args) = (wide(file.as_os_str()), wide("/UPDATE".as_ref()));
    unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), file.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) as usize > 32 }
}

/// Leftovers of an earlier update.
fn tidy() {
    if cfg!(windows) {
        std::fs::remove_dir_all(download_folder()).ok();
    }
}

impl App {
    /// What both windows show about updates.
    pub fn show_update(&self) {
        let update = self.update.borrow();
        let release = update.release.as_ref();
        let have = trf("You have version {}", &[MINE]);
        let found = release.map(|r| trf("TopPlayer {} is out", &[&r.version]));
        let direct = release.is_some_and(|r| r.file.is_some());
        let go = if direct { "Update now" } else { "Open the download page" };
        let (line, note, act, button) = match &update.stage {
            Stage::Idle => (have, String::new(), "look", "Check now"),
            Stage::Looking => (have, tr("Looking for a newer version…"), "", ""),
            Stage::Newest => (tr("TopPlayer is up to date"), have, "look", "Check now"),
            Stage::Found => (found.unwrap_or_default(), have, if direct { "get" } else { "page" }, go),
            Stage::Loading(part) => (found.unwrap_or_default(), trf("Downloading, {} %", &[&((part * 100.0) as u32).to_string()]), "stop", "Cancel"),
            Stage::Ready(_) => (found.unwrap_or_default(), tr("Downloaded. TopPlayer closes, updates and opens again."), "restart", "Restart now"),
            Stage::Failed(why) if release.is_some() => (found.unwrap_or_default(), trf("That did not work: {}", &[why]), if direct { "get" } else { "page" }, go),
            Stage::Failed(why) => (have, trf("That did not work: {}", &[why]), "look", "Check now"),
        };
        let news = News {
            line: line.into(),
            note: note.into(),
            notes: release.map(|r| r.notes.as_str()).unwrap_or_default().into(),
            act: act.into(),
            button: tr(button).into(),
            done: if let Stage::Loading(part) = update.stage { part } else { -1.0 },
            out: release.is_some(),
        };
        self.prefs.set_news(news.clone());
        if let Some(ui) = self.ui.upgrade() {
            ui.set_news(news);
        }
    }

    fn update_stage(&self, stage: Stage) {
        self.update.borrow_mut().stage = stage;
        self.show_update();
    }

    /// At the start: speak up only when there is something new.
    pub fn first_look(&self) {
        self.show_update();
        if self.shot_path.is_some() && std::env::var_os(TEST_SERVER).is_none() {
            return;
        }
        tidy();
        if self.on("update-check") {
            self.look_for_update(true);
        }
    }

    fn look_for_update(&self, quiet: bool) {
        self.update_stage(Stage::Looking);
        std::thread::spawn(move || {
            let answer = latest();
            later(move |a| {
                match answer {
                    Ok(r) if newer(&r.version, MINE) => {
                        a.update.borrow_mut().release = Some(r);
                        a.update_stage(Stage::Found);
                        if quiet && let Some(ui) = a.ui.upgrade() {
                            ui.set_news_open(true);
                        }
                    }
                    Ok(_) => a.update_stage(Stage::Newest),
                    // No network is no news.
                    Err(_) if quiet => a.update_stage(Stage::Idle),
                    Err(e) => a.update_stage(Stage::Failed(e)),
                }
            });
        });
    }

    /// A button of the update notice or of its settings page.
    pub fn update_act(&self, act: &str) {
        match act {
            "look" => self.look_for_update(false),
            "get" => self.get_update(),
            "stop" => self.update.borrow().stop.store(true, Ordering::Relaxed),
            "restart" => self.restart_for_update(),
            "page" => {
                let page = self.update.borrow().release.as_ref().map_or(format!("{PROJECT}/releases"), |r| format!("{PROJECT}/releases/tag/v{}", r.version));
                if self.shot_path.is_some() { println!("visit = {page}") } else { crate::system::open_outside(page) }
            }
            _ => {}
        }
    }

    fn get_update(&self) {
        let Some(asset) = self.update.borrow().release.as_ref().and_then(|r| r.file.clone()) else { return };
        let stop = Arc::new(AtomicBool::new(false));
        self.update.borrow_mut().stop = stop.clone();
        self.update_stage(Stage::Loading(0.0));
        std::thread::spawn(move || {
            let result = place(&asset).and_then(|to| {
                let result = fetch(&asset, &to, &stop, |part| later(move |a| a.update_progress(part)));
                if result.is_err() {
                    std::fs::remove_file(&to).ok();
                }
                result.map(|_| to)
            });
            later(move |a| match result {
                Ok(file) => {
                    a.update_stage(Stage::Ready(file));
                    // Never cut into a film. Without one there is nothing to wait for.
                    if a.player.flag("idle-active") {
                        a.restart_for_update();
                    }
                }
                Err(e) if e.is_empty() => a.update_stage(Stage::Found),
                Err(e) => a.update_stage(Stage::Failed(e)),
            });
        });
    }

    fn update_progress(&self, part: f32) {
        if matches!(self.update.borrow().stage, Stage::Loading(_)) {
            self.update_stage(Stage::Loading(part));
        }
    }

    fn restart_for_update(&self) {
        #[cfg(windows)]
        if let Stage::Ready(file) = &self.update.borrow().stage && !run_setup(file) {
            self.say("The installer did not start");
            return;
        }
        self.update.borrow_mut().restart = true;
        slint::quit_event_loop().ok();
    }

    /// After the window closed: put a finished download in place, and start it if that was asked for.
    pub fn finish_update(&self) {
        let update = self.update.borrow();
        let Stage::Ready(file) = &update.stage else { return };
        if cfg!(windows) {
            // The installer does the rest, also starting the new version.
            if !update.restart {
                tidy();
            }
            return;
        }
        // Its own name has to be read before the file is replaced.
        let Ok(own) = std::env::current_exe() else { return };
        if let Err(e) = std::fs::rename(file, &own) {
            eprintln!("{}: {e}", own.display());
        } else if update.restart {
            crate::system::program(&own).spawn().ok();
        }
    }

    pub fn set_news_quiet(&self, quiet: bool) {
        self.set_opt("update-check", if quiet { "no" } else { "yes" });
    }

    pub fn close_news(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_news_open(false);
            ui.invoke_focus_keys();
        }
        if !self.on("update-check") {
            self.say("You can still look for updates in the preferences");
        }
    }

    /// For tests.
    pub fn update_text(&self) -> String {
        let n = self.prefs.get_news();
        format!("{} | {} | {} | {}", n.line, n.note, n.act, self.ui.upgrade().is_some_and(|ui| ui.get_news_open()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.1.2", "0.1.1") && newer("0.1.10", "0.1.9") && newer("0.2", "0.1.9") && newer("1.0.0", "0.9.9"));
        assert!(!newer("0.1.1", "0.1.1") && !newer("0.1.0", "0.1.1") && !newer("nonsense", "0.1.1") && !newer("", "0.1.1"));
    }

    #[test]
    fn release_notes_as_plain_text() {
        let text = "The new one.\n\n## What's new\r\n\r\n- **Installer** for `Windows`, see [the guide](https://x.y/z)\n| a | b |\n### More\n* Two [brackets]\n\n## Which file?\n| table |";
        assert_eq!(plain(text), "•  Installer for Windows, see the guide\nMore\n•  Two [brackets]");
        assert_eq!(plain("Just text"), "Just text");
        assert_eq!(without_links("[a](b) and [c](d)!"), "a and c!");
    }

    #[test]
    fn takes_files_only_from_the_project() {
        let end = wanted().unwrap_or("-linux-x86_64".into());
        let answer = |url: &str| serde_json::json!({"tag_name": "v9.8.7", "body": "x", "assets": [
            {"name": "SHA256SUMS", "browser_download_url": "https://good/SHA256SUMS", "size": 1, "digest": "sha256:00"},
            {"name": format!("topplayer-9.8.7{end}"), "browser_download_url": url, "size": 5, "digest": "sha256:AB"},
        ]});
        let good = read(&answer("https://good/file"), "https://good/").unwrap();
        assert_eq!(good.version, "9.8.7");
        assert_eq!(good.file.map(|f| f.sha256), wanted().map(|_| "ab".into()));
        assert_eq!(read(&answer("https://bad/file"), "https://good/").unwrap().file, None);
        assert_eq!(read(&serde_json::json!({"message": "rate limit"}), ""), None);
    }

    #[test]
    fn damaged_downloads_are_refused() {
        let file = std::env::temp_dir().join(format!("topplayer-update-{}", std::process::id()));
        std::fs::write(&file, "hello").unwrap();
        let asset = Asset { name: "a".into(), url: "b".into(), size: 5, sha256: "0".repeat(64) };
        assert!(check(&file, &asset).is_err());
        // The right sum, but not our program.
        let asset = Asset { sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into(), ..asset };
        assert_eq!(check(&file, &asset).is_ok(), cfg!(windows));
        std::fs::remove_file(file).unwrap();
    }
}
