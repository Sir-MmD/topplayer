//! Media keys and the system's playback display on Windows and macOS, and handing files to a player
//! that is already open.

use crate::{App, later};
use souvlaki::{MediaControlEvent as Key, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::cell::RefCell;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

/// What the desktop shows about playback.
#[derive(Clone, Default, PartialEq)]
pub struct Now {
    pub status: &'static str,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub seconds: f64,
    pub position: f64,
    pub volume: f64,
    pub speed: f64,
    pub repeat: String,
    pub shuffle: bool,
    pub full: bool,
}

thread_local! {
    /// They belong to the window's thread. `None` inside when the system refused them.
    static CONTROLS: RefCell<Option<Option<MediaControls>>> = const { RefCell::new(None) };
}

fn pressed(key: Key) {
    let seconds = |d: Duration, way| if way == SeekDirection::Forward { d.as_secs_f64() } else { -d.as_secs_f64() }.to_string();
    later(move |a| match key {
        Key::Play if a.is_playing() => {}
        Key::Pause => a.set("pause", "yes"),
        Key::Play | Key::Toggle => a.action("play"),
        Key::Next => a.action("next"),
        Key::Previous => a.action("previous"),
        Key::Stop => a.action("stop"),
        Key::Seek(way) => a.run(&["seek", &seconds(Duration::from_secs(5), way), "relative+exact"]),
        Key::SeekBy(way, by) => a.run(&["seek", &seconds(by, way), "relative+exact"]),
        Key::SetPosition(MediaPosition(at)) => a.run(&["seek", &at.as_secs_f64().to_string(), "absolute+exact"]),
        Key::SetVolume(v) => a.set("volume", &(v * 100.0).to_string()),
        Key::OpenUri(uri) => a.open(vec![crate::address::path_of(&uri)]),
        Key::Raise => a.raise(),
        Key::Quit => a.action("quit"),
        _ => {}
    });
}

fn connect(app: &App) -> Option<MediaControls> {
    #[cfg(windows)]
    let hwnd = {
        use slint::ComponentHandle;
        use slint::winit_030::{WinitWindowAccessor, winit::raw_window_handle::{HasWindowHandle, RawWindowHandle}};
        let handle = app.ui.upgrade()?.window().with_winit_window(|w| w.window_handle().map(|h| h.as_raw()).ok()).flatten()?;
        let RawWindowHandle::Win32(h) = handle else { return None };
        Some(h.hwnd.get() as *mut std::ffi::c_void)
    };
    #[cfg(not(windows))]
    let hwnd = {
        let _ = app;
        None
    };
    let made = MediaControls::new(PlatformConfig { dbus_name: "topplayer", display_name: "TopPlayer", hwnd }).and_then(|mut c| c.attach(pressed).map(|()| c));
    made.map_err(|e| eprintln!("Media keys are off: {e}")).ok()
}

fn show(app: &App, new: &Now, old: &Now) {
    CONTROLS.with_borrow_mut(|c| {
        let Some(controls) = c.get_or_insert_with(|| connect(app)) else { return };
        if (&old.title, &old.artist, old.seconds as i64) != (&new.title, &new.artist, new.seconds as i64) {
            let duration = Duration::try_from_secs_f64(new.seconds).ok();
            controls.set_metadata(MediaMetadata { title: Some(&new.title), artist: Some(&new.artist).filter(|a| !a.is_empty()).map(String::as_str), duration, ..Default::default() }).ok();
        }
        if old.status != new.status || (new.position - old.position).abs() > 2.0 {
            let progress = Duration::try_from_secs_f64(new.position).ok().map(MediaPosition);
            controls.set_playback(match new.status {
                "Playing" => MediaPlayback::Playing { progress },
                "Paused" => MediaPlayback::Paused { progress },
                _ => MediaPlayback::Stopped,
            }).ok();
        }
    });
}

/// Offer the controls. Send a [`Now`] whenever something changes.
pub fn start() -> Sender<Now> {
    let (send, receive) = channel::<Now>();
    let mut old = Now::default();
    let bring = move || {
        while let Ok(new) = receive.recv() {
            let before = std::mem::replace(&mut old, new.clone());
            later(move |a| show(a, &new, &before));
        }
    };
    std::thread::Builder::new().name("media keys".into()).spawn(bring).expect("thread");
    #[cfg(windows)]
    std::thread::Builder::new().name("open files".into()).spawn(pipe::serve).expect("thread");
    send
}

/// Hand the files to a player that is already running. False when there is none.
/// macOS does this by itself, see [`crate::mac`].
pub fn hand_over(files: &[String]) -> bool {
    #[cfg(windows)]
    return pipe::send(files);
    #[cfg(not(windows))]
    {
        let _ = files;
        false
    }
}

/// A named pipe that only this user can write to. Files come one per line.
#[cfg(windows)]
mod pipe {
    use super::later;
    use std::io::{Read, Write};
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS, PIPE_WAIT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    fn name() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        format!(r"\\.\pipe\TopPlayer-{}", user.replace('\\', "_"))
    }

    pub fn send(files: &[String]) -> bool {
        let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(name()) else { return false };
        // Lets the open window come to the front in our place.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        pipe.write_all(files.join("\n").as_bytes()).is_ok()
    }

    pub fn serve() {
        let wide: Vec<u16> = name().encode_utf16().chain([0]).collect();
        // A second window finds the name taken, and leaves the files to the first.
        let raw = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_REJECT_REMOTE_CLIENTS | PIPE_WAIT, 1, 0, 1 << 16, 0, std::ptr::null()) };
        if raw == INVALID_HANDLE_VALUE {
            return;
        }
        let mut pipe = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(raw) });
        loop {
            unsafe { ConnectNamedPipe(raw, std::ptr::null_mut()) };
            let mut bytes = Vec::new();
            // The end of the other side counts as an error here.
            pipe.read_to_end(&mut bytes).ok();
            unsafe { DisconnectNamedPipe(raw) };
            let files: Vec<String> = String::from_utf8_lossy(&bytes).lines().filter(|l| !l.is_empty()).map(String::from).collect();
            if files.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }
            later(move |a| {
                a.open(files);
                a.raise();
            });
        }
    }
}
