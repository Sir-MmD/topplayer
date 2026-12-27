//! The icon of a window on Wayland.
//!
//! A desktop finds the icon through the menu entry of an installed app. The single file has none, so
//! each window also brings its own pictures, for desktops that take them.

use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_registry::{Event, WlRegistry}, wl_shm::{Format, WlShm}, wl_shm_pool::WlShmPool};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::toplevel_icon::v1::client::{xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1 as Manager, xdg_toplevel_icon_v1::XdgToplevelIconV1 as Icon};

const PICTURES: &[u8] = include_bytes!("../../../packaging/icons/topplayer.ico");

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: Icon);

/// Every size in the icon file: its width, and the pixels as Wayland wants them.
fn pictures() -> Vec<(i32, Vec<u8>)> {
    let number = |at: usize| u32::from_le_bytes(PICTURES[at..at + 4].try_into().expect("four bytes")) as usize;
    (0..usize::from(PICTURES[4]))
        .filter_map(|i| {
            let (length, start) = (number(6 + 16 * i + 8), number(6 + 16 * i + 12));
            let picture = image::load_from_memory(&PICTURES[start..start + length]).ok()?.to_rgba8();
            let pixels = picture.pixels().flat_map(|p| {
                let [r, g, b, a] = p.0;
                let dim = |c: u8| (u32::from(c) * u32::from(a) / 255) as u8;
                [dim(b), dim(g), dim(r), a]
            });
            Some((picture.width() as i32, pixels.collect()))
        })
        .collect()
}

/// Give a window the app's icon. It shows with the window's next frame.
///
/// # Safety
/// `display` must be a live `wl_display`, and `window` a live `xdg_toplevel` on it.
pub unsafe fn set(display: *mut std::ffi::c_void, window: *mut std::ffi::c_void) -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    let window = XdgToplevel::from_id(&connection, unsafe { ObjectId::from_ptr(XdgToplevel::interface(), window.cast()) }?)?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let handle = queue.handle();
    let manager: Manager = globals.bind(&handle, 1..=1, ())?;
    let shm: WlShm = globals.bind(&handle, 1..=1, ())?;

    let pictures = pictures();
    let fd = unsafe { libc::memfd_create(c"topplayer-icon".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    pictures.iter().try_for_each(|p| file.write_all(&p.1))?;
    let pool = shm.create_pool(file.as_fd(), pictures.iter().map(|p| p.1.len()).sum::<usize>() as i32, &handle, ());
    let icon = manager.create_icon(&handle, ());
    icon.set_name("topplayer".into());
    let mut start = 0;
    let buffers: Vec<WlBuffer> = pictures
        .iter()
        .map(|(size, pixels)| {
            let buffer = pool.create_buffer(start, *size, *size, size * 4, Format::Argb8888, &handle, ());
            icon.add_buffer(&buffer, 1);
            start += pixels.len() as i32;
            buffer
        })
        .collect();
    manager.set_icon(&window, Some(&icon));
    // The icon has to go before its pictures.
    icon.destroy();
    buffers.iter().for_each(WlBuffer::destroy);
    pool.destroy();
    manager.destroy();
    queue.roundtrip(&mut State)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_every_size() {
        let all = super::pictures();
        assert_eq!(all.iter().map(|p| p.0).collect::<Vec<_>>(), [16, 20, 24, 32, 40, 48, 64, 256]);
        assert!(all.iter().all(|(size, pixels)| pixels.len() == (size * size * 4) as usize));
    }
}
