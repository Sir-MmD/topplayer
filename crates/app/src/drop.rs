//! Files dragged onto the window from a file manager.
//!
//! The window library handles this on X11 only, so on Wayland we listen on the same connection
//! with our own data device.

use crate::later;
use std::io::Read;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::{wl_data_device, wl_data_device_manager::{DndAction, WlDataDeviceManager}, wl_data_offer, wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child};

const FILES: &str = "text/uri-list";

/// A file path from a `file://` address; other addresses stay as they are.
pub fn path_of(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else { return uri.to_string() };
    let rest = &rest[rest.find('/').unwrap_or(0)..];
    let (mut out, bytes, mut i) = (Vec::new(), rest.as_bytes(), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode a path for an address.
pub fn encode(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn paths(list: &str) -> Vec<String> {
    list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(path_of).collect()
}

#[derive(Default)]
struct State {
    seats: Vec<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    devices: Vec<wl_data_device::WlDataDevice>,
    /// Offers that hold files.
    with_files: Vec<ObjectId>,
    offer: Option<wl_data_offer::WlDataOffer>,
    x: f64,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_seat" => state.seats.push(registry.bind(name, version.min(5), queue, ())),
                "wl_data_device_manager" => state.manager = Some(registry.bind(name, version.min(3), queue, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_data_offer::WlDataOffer, ()> for State {
    fn event(state: &mut Self, offer: &wl_data_offer::WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = event && mime_type == FILES {
            state.with_files.push(offer.id());
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &wl_data_device::WlDataDevice, event: wl_data_device::Event, _: &(), connection: &Connection, _: &QueueHandle<Self>) {
        use wl_data_device::Event;
        match event {
            Event::Enter { serial, x, id: Some(offer), .. } => {
                state.x = x;
                if state.with_files.contains(&offer.id()) {
                    offer.accept(serial, Some(FILES.into()));
                    if offer.version() >= 3 {
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    state.offer = Some(offer);
                    later(|a| a.drag_over(true));
                }
            }
            Event::Motion { x, .. } => state.x = x,
            Event::Leave => {
                if let Some(offer) = state.offer.take() {
                    offer.destroy();
                    later(|a| a.drag_over(false));
                }
                state.with_files.clear();
            }
            Event::Drop => {
                let Some(offer) = state.offer.take() else { return };
                state.with_files.clear();
                let mut ends = [0; 2];
                if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                    return;
                }
                let [read, write] = ends.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
                offer.receive(FILES.into(), write.as_fd());
                connection.flush().ok();
                drop(write);
                let (x, connection) = (state.x, connection.clone());
                // The other app writes when it likes, so wait away from the event queue.
                std::thread::spawn(move || {
                    let mut text = String::new();
                    std::fs::File::from(read).read_to_string(&mut text).ok();
                    if offer.version() >= 3 {
                        offer.finish();
                    }
                    offer.destroy();
                    connection.flush().ok();
                    let files = paths(&text);
                    later(move |a| {
                        a.drag_over(false);
                        a.dropped(files, x as f32);
                    });
                });
            }
            _ => {}
        }
    }

    event_created_child!(State, wl_data_device::WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ())]);
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlDataDeviceManager);

/// Listen on the window's own Wayland connection.
///
/// # Safety
/// `display` must be a live `wl_display` that outlives the program's use of windows.
pub unsafe fn listen(display: *mut std::ffi::c_void) {
    let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    std::thread::Builder::new()
        .name("file drops".into())
        .spawn(move || {
            let mut queue = connection.new_event_queue();
            let handle = queue.handle();
            connection.display().get_registry(&handle, ());
            let mut state = State::default();
            if queue.roundtrip(&mut state).is_err() {
                return;
            }
            if let Some(manager) = &state.manager {
                state.devices = state.seats.iter().map(|s| manager.get_data_device(s, &handle, ())).collect();
            }
            while queue.blocking_dispatch(&mut state).is_ok() {}
        })
        .expect("thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(paths("# comment\r\nfile:///v/My%20film%20%C3%BC.mkv\r\nhttp://a/b%20c\r\n"), ["/v/My film ü.mkv", "http://a/b%20c"]);
        assert_eq!(path_of("file://host/v/100%.mkv"), "/v/100%.mkv");
        assert_eq!(path_of(&format!("file://{}", encode("/v/ü 1%.mkv"))), "/v/ü 1%.mkv");
    }
}
