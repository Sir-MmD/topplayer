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

pub fn open_folder(folder: &Path) {
    let opener = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    program(opener).arg(folder).spawn().ok();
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
    }
}
