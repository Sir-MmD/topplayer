//! What differs between Linux, Windows and macOS: folders, power, the console, starting programs.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The user's own folder.
pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| ".".into())
}

/// Where settings and history live.
pub fn folders() -> (PathBuf, PathBuf) {
    let place = |var: &str, fallback: &str| std::env::var_os(var).map_or_else(|| home().join(fallback), PathBuf::from);
    if cfg!(windows) {
        let one = place("APPDATA", "AppData/Roaming").join("TopPlayer");
        (one.clone(), one)
    } else if cfg!(target_os = "macos") {
        let one = home().join("Library/Application Support/TopPlayer");
        (one.clone(), one)
    } else {
        (place("XDG_CONFIG_HOME", ".config").join("topplayer"), place("XDG_DATA_HOME", ".local/share").join("topplayer"))
    }
}

/// A title as part of a file name.
pub fn file_name(title: &str) -> String {
    let bad = |c: char| c == '/' || cfg!(windows) && (r#"<>:"\|?*"#.contains(c) || c.is_control());
    title.replace(bad, "_")
}

/// The languages of the system's settings, such as `tr_TR` or `de-DE`.
pub fn language() -> String {
    let named = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    #[cfg(not(target_os = "linux"))]
    let named = sys_locale::get_locale().or(named);
    named.unwrap_or_default()
}

/// A program that opens no console window of its own.
pub fn program(name: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(name);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    c
}

/// Show a folder in the file manager, or a web address in the browser.
pub fn open_outside(what: impl AsRef<std::ffi::OsStr>) {
    let opener = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    program(opener).arg(what).spawn().ok();
}

/// The address of the first camera.
pub fn webcam() -> Option<String> {
    if cfg!(target_os = "linux") {
        return Path::new("/dev/video0").exists().then(|| "av://v4l2:/dev/video0".into());
    }
    if cfg!(target_os = "macos") {
        return Some("av://avfoundation:0".into());
    }
    // Windows knows cameras by name only. ffmpeg lists them among its messages.
    let out = crate::tools::command("ffmpeg").args(["-hide_banner", "-f", "dshow", "-list_devices", "true", "-i", "none"]).stdin(Stdio::null()).output().ok()?;
    camera_in(&String::from_utf8_lossy(&out.stderr)).map(|name| format!("av://dshow:video={name}"))
}

fn camera_in(list: &str) -> Option<String> {
    list.lines().find_map(|l| Some(l.trim_end().strip_suffix("\" (video)")?.split_once('"')?.1.to_string()))
}

/// Sleep or shut down. `what` is `suspend` or `poweroff`.
pub fn power(what: &str) {
    let sleep = what == "suspend";
    #[cfg(windows)]
    if sleep {
        unsafe { windows_sys::Win32::System::Power::SetSuspendState(false, false, false) };
        return;
    }
    let (name, args): (_, &[&str]) = if cfg!(windows) {
        ("shutdown", &["/s", "/t", "0"])
    } else if cfg!(target_os = "macos") {
        ("osascript", if sleep { &["-e", "tell application \"System Events\" to sleep"] } else { &["-e", "tell application \"System Events\" to shut down"] })
    } else {
        ("systemctl", if sleep { &["suspend"] } else { &["poweroff"] })
    };
    program(name).args(args).spawn().ok();
}

/// Put this program into the user's app menu with its icon, or take it out again.
#[cfg(target_os = "linux")]
pub fn menu_entry(add: bool) -> std::io::Result<()> {
    let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home().join(".local/share"), PathBuf::from);
    let program_file = std::env::current_exe()?;
    let files = [
        (data.join("applications/topplayer.desktop"), entry_for(&program_file.to_string_lossy())),
        (data.join("icons/hicolor/scalable/apps/topplayer.svg"), include_str!("../../../packaging/topplayer.svg").into()),
    ];
    for (path, text) in &files {
        if add {
            std::fs::create_dir_all(path.parent().expect("folder"))?;
            std::fs::write(path, text)?;
            println!("added {}", path.display());
        } else if path.exists() {
            std::fs::remove_file(path)?;
            println!("removed {}", path.display());
        }
    }
    // Desktops notice the entry by themselves. This one is for "Open with" lists.
    program("update-desktop-database").arg(data.join("applications")).stdout(Stdio::null()).stderr(Stdio::null()).status().ok();
    Ok(())
}

/// The menu entry, starting the program at `path`.
#[cfg(target_os = "linux")]
fn entry_for(path: &str) -> String {
    // Quoted as the desktop entry rules ask: once for the command line, once for the file itself.
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    include_str!("../../../packaging/topplayer.desktop").replace("Exec=topplayer", &format!("Exec={quoted}"))
}

/// Holds off the screen lock and sleep for as long as it exists.
pub struct Awake(Option<Child>);

impl Awake {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        }
        if cfg!(windows) {
            return Self(None);
        }
        let mut c = if cfg!(target_os = "macos") { program("caffeinate") } else { program("systemd-inhibit") };
        if cfg!(target_os = "macos") {
            c.args(["-d", "-i", "-w", &std::process::id().to_string()]);
        } else {
            c.args(["--what=idle:sleep", "--who=TopPlayer", "--why=Playing a video", "sleep", "infinity"]);
        }
        Self(c.stderr(Stdio::null()).spawn().ok())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Power::SetThreadExecutionState(windows_sys::Win32::System::Power::ES_CONTINUOUS);
        }
        if let Some(child) = &mut self.0 {
            child.kill().ok();
            child.wait().ok();
        }
    }
}

/// Windows gives programs with windows no console. Borrow the one we were started from, if any.
pub fn console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
        // A pipe or file given to us stays in use.
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_folders() {
        assert_eq!(file_name("a/b"), "a_b");
        assert_eq!(file_name("Film: 1?"), if cfg!(windows) { "Film_ 1_" } else { "Film: 1?" });
        assert!(folders().0.is_absolute());
        let list = "[in#0 @ 01] \"Microphone\" (audio)\r\n[in#0 @ 01] \"FHD cam: left\" (video)\r\n[in#0 @ 01] \"Other\" (video)\r\n";
        assert_eq!(camera_in(list).as_deref(), Some("FHD cam: left"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn menu_entry_starts_this_file() {
        let entry = entry_for("/home/a b/100%/$top");
        assert!(entry.contains("\nExec=\"/home/a b/100%%/\\\\$top\" %U\n"), "{entry}");
        assert!(entry.contains("\" --new-window\n"));
    }
}
