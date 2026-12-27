//! A small safe layer over libmpv: commands, properties, events and OpenGL frames.

use libmpv2_sys as sys;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::Arc;

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn check(code: c_int) -> Result<()> {
    if code >= 0 {
        return Ok(());
    }
    Err(Error(unsafe { CStr::from_ptr(sys::mpv_error_string(code)) }.to_string_lossy().into_owned()))
}

fn c(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| Error("text contains a zero byte".into()))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    FileLoaded,
    /// Playback of a file ended; holds the reason when it failed.
    EndFile(Option<String>),
    /// A seek finished, or playback of a new file began.
    Restarted,
    /// An observed property changed.
    Changed(String),
    Shutdown,
}

struct Handle(*mut sys::mpv_handle);
// libmpv's client API is thread safe.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { sys::mpv_terminate_destroy(self.0) }
    }
}

#[derive(Clone)]
pub struct Player(Arc<Handle>);

type Callback = Box<dyn Fn() + Send + Sync>;

unsafe extern "C" fn call(data: *mut c_void) {
    unsafe { (*data.cast::<Callback>())() }
}

impl Player {
    pub fn new(options: &[(&str, &str)]) -> Result<Self> {
        unsafe extern "C" {
            fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
        }
        const LC_NUMERIC: c_int = 1;
        unsafe {
            // libmpv refuses to start when decimals use a comma.
            setlocale(LC_NUMERIC, c"C".as_ptr());
            let raw = sys::mpv_create();
            if raw.is_null() {
                return Err(Error("could not create the mpv player".into()));
            }
            let player = Self(Arc::new(Handle(raw)));
            for (key, value) in options {
                let (k, v) = (c(key)?, c(value)?);
                check(sys::mpv_set_option_string(raw, k.as_ptr(), v.as_ptr())).map_err(|e| Error(format!("{key}={value}: {e}")))?;
            }
            check(sys::mpv_initialize(raw))?;
            Ok(player)
        }
    }

    fn raw(&self) -> *mut sys::mpv_handle {
        self.0.0
    }

    pub fn command(&self, args: &[&str]) -> Result<()> {
        let owned = args.iter().map(|a| c(a)).collect::<Result<Vec<_>>>()?;
        let mut list: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        list.push(std::ptr::null());
        check(unsafe { sys::mpv_command(self.raw(), list.as_mut_ptr()) }).map_err(|e| Error(format!("{}: {e}", args.join(" "))))
    }

    pub fn set(&self, name: &str, value: &str) -> Result<()> {
        let (n, v) = (c(name)?, c(value)?);
        check(unsafe { sys::mpv_set_property_string(self.raw(), n.as_ptr(), v.as_ptr()) }).map_err(|e| Error(format!("{name}={value}: {e}")))
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let n = c(name).ok()?;
        unsafe {
            let p = sys::mpv_get_property_string(self.raw(), n.as_ptr());
            if p.is_null() {
                return None;
            }
            let text = CStr::from_ptr(p).to_string_lossy().into_owned();
            sys::mpv_free(p.cast());
            Some(text)
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        let n = c(name).ok()?;
        let mut value = 0f64;
        let code = unsafe { sys::mpv_get_property(self.raw(), n.as_ptr(), sys::mpv_format_MPV_FORMAT_DOUBLE, (&raw mut value).cast()) };
        (code >= 0).then_some(value)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.get(name).as_deref() == Some("yes")
    }

    pub fn observe(&self, name: &str) -> Result<()> {
        let n = c(name)?;
        check(unsafe { sys::mpv_observe_property(self.raw(), 0, n.as_ptr(), sys::mpv_format_MPV_FORMAT_NONE) })
    }

    /// Runs on an mpv thread when [`Player::events`] has something. Must not call the player.
    pub fn on_wakeup(&self, f: impl Fn() + Send + Sync + 'static) {
        // Set once per player and kept for its whole life, so the box is leaked on purpose.
        let data = Box::into_raw(Box::new(Box::new(f) as Callback));
        unsafe { sys::mpv_set_wakeup_callback(self.raw(), Some(call), data.cast()) }
    }

    /// Let mpv play addresses that begin with `scheme`, read from what `open` returns for them.
    pub fn serve(&self, scheme: &str, open: impl Fn(&str) -> Option<Box<dyn Source>> + Send + Sync + 'static) -> Result<()> {
        let name = c(scheme)?;
        // Kept as long as the player, which has no call to take a protocol back.
        let data = Box::into_raw(Box::new(Box::new(open) as Opener));
        check(unsafe { sys::mpv_stream_cb_add_ro(self.raw(), name.as_ptr(), data.cast(), Some(open_source)) })
    }

    /// Everything that happened since the last call. Does not wait.
    pub fn events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        loop {
            let event = unsafe { &*sys::mpv_wait_event(self.raw(), 0.0) };
            #[allow(non_upper_case_globals)]
            out.push(match event.event_id {
                sys::mpv_event_id_MPV_EVENT_NONE => return out,
                sys::mpv_event_id_MPV_EVENT_SHUTDOWN => {
                    out.push(Event::Shutdown);
                    return out;
                }
                sys::mpv_event_id_MPV_EVENT_FILE_LOADED => Event::FileLoaded,
                sys::mpv_event_id_MPV_EVENT_PLAYBACK_RESTART => Event::Restarted,
                sys::mpv_event_id_MPV_EVENT_END_FILE => {
                    let end = unsafe { &*event.data.cast::<sys::mpv_event_end_file>() };
                    let failed = end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR;
                    Event::EndFile(failed.then(|| check(end.error).err().map_or("unknown error".into(), |e| e.0)))
                }
                sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
                    let p = unsafe { &*event.data.cast::<sys::mpv_event_property>() };
                    Event::Changed(unsafe { CStr::from_ptr(p.name) }.to_string_lossy().into_owned())
                }
                _ => continue,
            });
        }
    }
}

/// Data for an address served by the program itself.
pub trait Source: std::io::Read + std::io::Seek + Send {
    fn size(&self) -> u64;
}

type Opener = Box<dyn Fn(&str) -> Option<Box<dyn Source>> + Send + Sync>;

unsafe extern "C" fn open_source(data: *mut c_void, address: *mut c_char, info: *mut sys::mpv_stream_cb_info) -> c_int {
    let address = unsafe { CStr::from_ptr(address) }.to_string_lossy();
    let Some(source) = (unsafe { &*data.cast::<Opener>() })(&address) else { return sys::mpv_error_MPV_ERROR_LOADING_FAILED };
    let info = unsafe { &mut *info };
    info.cookie = Box::into_raw(Box::new(source)).cast();
    info.read_fn = Some(read_source);
    info.seek_fn = Some(seek_source);
    info.size_fn = Some(size_source);
    info.close_fn = Some(close_source);
    0
}

unsafe extern "C" fn read_source(cookie: *mut c_void, buffer: *mut c_char, size: u64) -> i64 {
    let (source, buffer) = unsafe { (&mut *cookie.cast::<Box<dyn Source>>(), std::slice::from_raw_parts_mut(buffer.cast::<u8>(), size as usize)) };
    source.read(buffer).map_or(-1, |n| n as i64)
}

unsafe extern "C" fn seek_source(cookie: *mut c_void, at: i64) -> i64 {
    let source = unsafe { &mut *cookie.cast::<Box<dyn Source>>() };
    source.seek(std::io::SeekFrom::Start(at as u64)).map_or(sys::mpv_error_MPV_ERROR_GENERIC.into(), |n| n as i64)
}

unsafe extern "C" fn size_source(cookie: *mut c_void) -> i64 {
    unsafe { &*cookie.cast::<Box<dyn Source>>() }.size() as i64
}

unsafe extern "C" fn close_source(cookie: *mut c_void) {
    drop(unsafe { Box::from_raw(cookie.cast::<Box<dyn Source>>()) });
}

/// Draws video frames with the caller's OpenGL context.
pub struct Video {
    raw: *mut sys::mpv_render_context,
    _on_frame: Box<Callback>,
    _player: Player,
    _chip: Option<std::fs::File>,
}

type Loader<'a> = &'a dyn Fn(&CStr) -> *const c_void;

unsafe extern "C" fn load(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { (*ctx.cast::<Loader>())(CStr::from_ptr(name)).cast_mut() }
}

fn number(file: Option<&std::fs::File>) -> c_int {
    #[cfg(unix)]
    return file.map_or(-1, std::os::fd::AsRawFd::as_raw_fd);
    #[cfg(not(unix))]
    file.map_or(-1, |_| -1)
}

impl Video {
    /// `on_frame` runs on an mpv thread when a redraw is needed. `chip` is the device file of the
    /// graphics chip that draws. Intel and AMD decoders need it to show frames without copying.
    ///
    /// # Safety
    /// An OpenGL context must be current, and stay current for every later call and for drop.
    pub unsafe fn new(player: &Player, mut loader: Loader, chip: Option<std::fs::File>, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let mut init = sys::mpv_opengl_init_params { get_proc_address: Some(load), get_proc_address_ctx: (&raw mut loader).cast() };
        let mut drm = sys::mpv_opengl_drm_params_v2 { fd: -1, crtc_id: -1, connector_id: -1, atomic_request_ptr: null_mut(), render_fd: number(chip.as_ref()) };
        let mut params = [
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE, c"opengl".as_ptr().cast_mut().cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, (&raw mut init).cast()),
            match chip {
                Some(_) => param(sys::mpv_render_param_type_MPV_RENDER_PARAM_DRM_DISPLAY_V2, (&raw mut drm).cast()),
                None => param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
            },
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
        ];
        let mut raw = null_mut();
        check(unsafe { sys::mpv_render_context_create(&raw mut raw, player.raw(), params.as_mut_ptr()) })?;
        let callback: Box<Callback> = Box::new(Box::new(on_frame));
        unsafe { sys::mpv_render_context_set_update_callback(raw, Some(call), (&raw const *callback).cast_mut().cast()) };
        Ok(Self { raw, _on_frame: callback, _player: player.clone(), _chip: chip })
    }

    /// Draw the current frame into a framebuffer, top row first.
    /// `deep` says that the picture has 10 bits per color instead of 8.
    pub fn render(&self, fbo: i32, w: i32, h: i32, deep: bool) -> Result<()> {
        const RGB10_A2: c_int = 0x8059;
        let mut target = sys::mpv_opengl_fbo { fbo, w, h, internal_format: if deep { RGB10_A2 } else { 0 } };
        let (mut flip, mut block, mut depth): (c_int, c_int, c_int) = (0, 0, if deep { 10 } else { 8 });
        let mut params = [
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_DEPTH, (&raw mut depth).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO, (&raw mut target).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y, (&raw mut flip).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, (&raw mut block).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
        ];
        unsafe {
            sys::mpv_render_context_update(self.raw);
            check(sys::mpv_render_context_render(self.raw, params.as_mut_ptr()))
        }
    }

    pub fn swapped(&self) {
        unsafe { sys::mpv_render_context_report_swap(self.raw) }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { sys::mpv_render_context_free(self.raw) }
    }
}

/// Draws frames into memory, for thumbnails.
pub struct SoftVideo {
    raw: *mut sys::mpv_render_context,
    _player: Player,
}

impl SoftVideo {
    pub fn new(player: &Player) -> Result<Self> {
        let mut params = [
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE, c"sw".as_ptr().cast_mut().cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
        ];
        let mut raw = null_mut();
        check(unsafe { sys::mpv_render_context_create(&raw mut raw, player.raw(), params.as_mut_ptr()) })?;
        Ok(Self { raw, _player: player.clone() })
    }

    /// Whether a frame waits to be fetched. The player holds everything else until it is.
    pub fn waiting(&self) -> bool {
        unsafe { sys::mpv_render_context_update(self.raw) & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0 }
    }

    /// The current frame as RGBA rows, `w` by `h` pixels.
    pub fn render(&self, w: usize, h: usize) -> Result<Vec<u8>> {
        let mut pixels = vec![0u8; w * h * 4];
        let mut size: [c_int; 2] = [w as c_int, h as c_int];
        let mut stride = w * 4;
        let mut block: c_int = 0;
        let mut params = [
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE, size.as_mut_ptr().cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT, c"rgb0".as_ptr().cast_mut().cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE, (&raw mut stride).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER, pixels.as_mut_ptr().cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, (&raw mut block).cast()),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
        ];
        unsafe {
            sys::mpv_render_context_update(self.raw);
            check(sys::mpv_render_context_render(self.raw, params.as_mut_ptr()))?;
        }
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Ok(pixels)
    }
}

impl Drop for SoftVideo {
    fn drop(&mut self) {
        unsafe { sys::mpv_render_context_free(self.raw) }
    }
}

fn param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_, data }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn plays_a_file() {
        let p = Player::new(&[("vo", "null"), ("ao", "null"), ("config", "no")]).unwrap();
        p.observe("pause").unwrap();
        p.command(&["loadfile", "av://lavfi:testsrc=size=320x180:rate=30:duration=5"]).unwrap();
        let start = Instant::now();
        let mut seen = Vec::new();
        while !seen.contains(&Event::FileLoaded) && start.elapsed() < Duration::from_secs(10) {
            seen.extend(p.events());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(seen.contains(&Event::FileLoaded), "{seen:?}");
        p.set("pause", "yes").unwrap();
        assert!(p.flag("pause"));
        assert_eq!(p.number("width"), Some(320.0));
        assert!(p.set("no-such-property", "1").is_err());
    }
}
