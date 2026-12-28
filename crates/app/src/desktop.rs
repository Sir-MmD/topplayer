//! Window behaviour that depends on the desktop: raising, staying on top, screen size, and a
//! second sound output or a picture for music.

use crate::App;
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit};
use topplayer_core::Player;

#[cfg(target_os = "linux")]
/// Ask KWin to keep our windows above others, since Wayland has no request for it.
fn keep_above(on: bool) -> zbus::Result<()> {
    let name = format!("topplayer{}", std::process::id());
    let file = std::env::temp_dir().join(format!("{name}.js"));
    std::fs::write(&file, format!("workspace.windowList().filter(w => w.pid === {}).forEach(w => {{ w.keepAbove = {on}; }});", std::process::id()))?;
    let bus = zbus::blocking::Connection::session()?;
    let scripts = zbus::blocking::Proxy::new(&bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting")?;
    let id: i32 = scripts.call("loadScript", &(file.to_string_lossy(), &name))?;
    zbus::blocking::Proxy::new(&bus, "org.kde.KWin", format!("/Scripting/Script{id}"), "org.kde.kwin.Script")?.call::<_, _, ()>("run", &())?;
    let _: bool = scripts.call("unloadScript", &(name))?;
    std::fs::remove_file(file)?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn on_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

/// The same file on another sound device, kept in step with the main player.
pub struct Second {
    player: Player,
    device: String,
    path: String,
    speed: f64,
}

impl App {
    pub fn raise(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.window().set_minimized(false);
            ui.window().with_winit_window(|w| w.focus_window());
        }
    }

    pub fn set_on_top(&self, on: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_on_top(on);
        #[cfg(target_os = "linux")]
        if on_wayland() {
            std::thread::spawn(move || {
                if let Err(e) = keep_above(on) && on {
                    eprintln!("Always on top needs KDE or X11: {e}");
                }
            });
        }
    }

    /// Resize the window so the video is shown at `factor` times its size, or as large as fits.
    pub fn window_size(&self, factor: f32) {
        let (Some(ui), (w, h)) = (self.ui.upgrade(), self.source()) else { return };
        if w == 0 || ui.get_full() {
            return;
        }
        let vr = self.state.borrow().vr;
        // A VR picture has no size of its own on screen, so use a common one.
        let (w, h) = if vr.projection.is_vr() { (1280.0, 720.0) } else {
            let aspect = self.player.number("video-params/aspect").unwrap_or(1.0) as f32;
            let eye = crate::video::eye_aspect(aspect, vr.layout, self.state.borrow().full_eyes);
            if vr.layout == topplayer_vr::Layout::TopBottom && aspect < 1.2 { (w as f32, w as f32 / eye) } else { (h as f32 * eye, h as f32) }
        };
        let scale = ui.window().scale_factor();
        let (side, bars) = if ui.get_bare() { (0.0, 0.0) } else { (if ui.get_show_list() { 312.0 } else { 0.0 }, 126.0) };
        let screen = ui.window().with_winit_window(|win: &winit::window::Window| win.current_monitor().map(|m| m.size())).flatten().map_or((1920.0, 1080.0), |s| (s.width as f32, s.height as f32));
        let room = ((screen.0 / scale * 0.95 - side) / (w / scale)).min((screen.1 / scale * 0.9 - bars) / (h / scale));
        let factor = factor.min(room);
        ui.window().set_size(slint::LogicalSize::new((w / scale * factor + side).max(640.0), (h / scale * factor + bars).max(420.0)));
    }

    /// Draw moving pictures for music that has none.
    pub fn show_visual(&self) {
        if self.player.flag("idle-active") {
            return;
        }
        let count = self.player.number("track-list/count").unwrap_or(0.0) as usize;
        let get = |i: usize, key: &str| self.player.get(&format!("track-list/{i}/{key}")).unwrap_or_default();
        let film = (0..count).any(|i| get(i, "type") == "video" && get(i, "albumart") != "yes" && get(i, "image") != "yes");
        let sound = (0..count).find(|i| get(*i, "type") == "audio").map(|i| get(i, "id"));
        let graph = match (sound, visual(&self.opt("visual"))) {
            (Some(id), Some(draw)) if !film => format!("[aid{id}]asplit[ao][s];[s]{draw},format=yuv420p[vo]"),
            _ => String::new(),
        };
        if self.player.get("lavfi-complex").unwrap_or_default() != graph {
            self.set("lavfi-complex", &graph);
        }
    }

    /// Keep the second sound output on the same file, place and speed.
    pub fn follow(&self) {
        let device = self.opt("second-output");
        let mut second = self.second.borrow_mut();
        let path = self.playing_path();
        if device.is_empty() || path.is_empty() {
            *second = None;
            return;
        }
        if second.as_ref().is_none_or(|s| s.device != device) {
            let quiet = if self.shot_path.is_some() { "null" } else { "" };
            let made = Player::new(&[("vo", "null"), ("vid", "no"), ("sid", "no"), ("config", "no"), ("ao", quiet), ("audio-device", &device), ("idle", "yes"), ("keep-open", "yes"), ("audio-client-name", "TopPlayer, second output")]);
            *second = made.ok().map(|player| Second { player, device, path: String::new(), speed: 0.0 });
        }
        let Some(s) = second.as_mut() else { return };
        if s.path != path {
            s.player.command(&["loadfile", &path]).ok();
            s.path = path;
        }
        s.player.events();
        for name in ["pause", "volume", "mute", "aid", "audio-pitch-correction"] {
            let value = self.player.get(name).unwrap_or_default();
            if s.player.get(name).unwrap_or_default() != value {
                s.player.set(name, &value).ok();
            }
        }
        let (Some(here), Some(there)) = (self.player.number("time-pos"), s.player.number("time-pos")) else { return };
        let (gap, speed) = (here - there, self.player.number("speed").unwrap_or(1.0));
        // Jump when far away, otherwise lean on the speed until the two meet.
        if gap.abs() > 0.4 {
            s.player.command(&["seek", &(here + 0.05).to_string(), "absolute+exact"]).ok();
        }
        let wanted = if gap.abs() > 0.4 || gap.abs() < 0.015 { speed } else { speed * (1.0 + gap.clamp(-0.1, 0.1)) };
        if (s.speed - wanted).abs() > 0.0005 {
            s.player.set("speed", &wanted.to_string()).ok();
            s.speed = wanted;
        }
    }

    /// Seconds the second output is behind, for tests.
    pub fn second_gap(&self) -> Option<f64> {
        let second = self.second.borrow();
        Some(self.player.number("time-pos")? - second.as_ref()?.player.number("time-pos")?)
    }
}

pub fn visual(name: &str) -> Option<&'static str> {
    Some(match name {
        "spectrum" => "showspectrum=s=1280x720:slide=scroll:color=magma:scale=cbrt",
        "bars" => "showcqt=s=1280x720:axis=0:fps=30",
        "waves" => "showwaves=s=1280x720:mode=cline:rate=30:colors=0xff2f4b|0x00c8e8",
        "scope" => "avectorscope=s=720x720:rate=30:draw=line:rc=240:gc=100:bc=74",
        _ => return None,
    })
}

impl App {
    /// Notice the pointer wherever it is in the window, and accept files dragged from other programs.
    pub fn watch_window(&self) {
        use slint::winit_030::EventResult;
        use winit::event::WindowEvent;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.window().on_winit_window_event(|_, event| {
            let app = crate::APP.with(|a| a.try_borrow().ok().and_then(|a| a.clone()));
            let list = || app.as_ref().and_then(|a| a.ui.upgrade()).is_some_and(|ui| ui.get_side_shown());
            match event {
                WindowEvent::CursorMoved { position, .. } => app.iter().for_each(|a| a.stir(Some((position.x, position.y)))),
                WindowEvent::MouseInput { .. } => app.iter().for_each(|a| a.stir(None)),
                // Scrolling or typing in the playlist keeps it open.
                WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. } if list() => app.iter().for_each(|a| a.stir(None)),
                WindowEvent::HoveredFile(_) => crate::later(|a| a.drag_over(true)),
                WindowEvent::HoveredFileCancelled => crate::later(|a| a.drag_over(false)),
                WindowEvent::DroppedFile(path) => {
                    let file = path.to_string_lossy().into_owned();
                    crate::later(move |a| {
                        a.drag_over(false);
                        a.dropped(vec![file], 0.0);
                    });
                }
                _ => {}
            }
            EventResult::Propagate
        });
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            let display = ui.window().with_winit_window(|w| w.display_handle().map(|d| d.as_raw()).ok()).flatten();
            if let Some(RawDisplayHandle::Wayland(d)) = display {
                unsafe { crate::drop::listen(d.display.as_ptr()) };
            }
        }
    }
}

/// Show the app's icon for a window, once the window is there. Only Wayland needs this.
pub fn show_icon<W: ComponentHandle + 'static>(window: slint::Weak<W>) {
    #[cfg(target_os = "linux")]
    slint::spawn_local(async move {
        use winit::platform::wayland::WindowExtWayland;
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
        let Some(w) = window.upgrade() else { return };
        let Ok(w) = w.window().winit_window().await else { return };
        if let (Some(top), Ok(RawDisplayHandle::Wayland(d))) = (w.xdg_toplevel(), w.display_handle().map(|d| d.as_raw())) {
            // A desktop without this protocol uses the icon of the menu entry.
            unsafe { crate::icon::set(d.display.as_ptr(), top.as_ptr()) }.ok();
            w.request_redraw();
        }
    })
    .ok();
    #[cfg(not(target_os = "linux"))]
    drop(window);
}
