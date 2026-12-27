//! Shows the video in a VR headset through OpenXR.
//!
//! The window draws each video frame into a texture. A thread of its own, with a GL context that
//! shares textures with the window's, draws the newest one for both eyes at the headset's pace, so
//! head movement stays smooth whatever the window or the film does.
//!
//! In laptops with two graphics chips the headset may hang on the other one. Then the thread draws
//! there, and a third one brings the frames over through main memory.

use glow::HasContext;
use khronos_egl as egl;
use openxr as xr;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use topplayer_vr::{EyeView, Projection, Renderer, Settings};

mod pack;

type Egl = egl::DynamicInstance<egl::EGL1_4>;
type Result<T> = std::result::Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// What the wearer did, or how the output ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The picture is in the headset. Holds the name of the headset.
    Started(String),
    /// The trigger or main button was pressed.
    Select,
    /// Over, with the reason if it failed.
    Ended(Option<String>),
}

/// How to show a frame: the VR and 3D settings, width through height of one eye's picture, and how
/// wide the cinema screen looks in degrees.
type Look = (Settings, f32, f32);

/// A frame on its way to the other graphics chip.
struct Parcel {
    size: (i32, i32),
    pixels: Vec<u8>,
    look: Look,
}

/// The newest video frame, in a texture that both contexts can use.
struct Picture {
    texture: glow::Texture,
    ready: glow::Fence,
}
// A fence is a name in the shared contexts, not memory of one thread.
unsafe impl Send for Picture {}

/// Words to float under the picture, as pixels with alpha multiplied in.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Words {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
struct Scene {
    picture: Option<Picture>,
    look: Look,
    text: String,
    words: Option<Words>,
    words_changed: bool,
    /// Pictures that were replaced before they were shown. Their fences still need deleting.
    old: Vec<glow::Fence>,
    recenter: bool,
    /// Set when the headset is on another graphics chip.
    post: Option<SyncSender<Parcel>>,
}
unsafe impl Send for Scene {}

impl Scene {
    fn replace(&mut self, texture: glow::Texture, ready: glow::Fence, look: Look) {
        if let Some(old) = self.picture.replace(Picture { texture, ready }) {
            self.old.push(old.ready);
        }
        self.look = look;
    }
}

/// The window's GL connection, to draw while the window itself is hidden.
pub struct Window {
    egl: Arc<Egl>,
    display: egl::Display,
    context: egl::Context,
    draw: Option<egl::Surface>,
    read: Option<egl::Surface>,
}

impl Window {
    /// The connection that is current now. Nothing when the window does not use EGL.
    pub fn current() -> Option<Self> {
        let egl = Arc::new(unsafe { Egl::load_required() }.ok()?);
        let (display, context) = (egl.get_current_display()?, egl.get_current_context()?);
        Some(Self { display, context, draw: egl.get_current_surface(egl::DRAW), read: egl.get_current_surface(egl::READ), egl })
    }

    /// Run something with this connection current, on the thread it came from, and put back what was current before.
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        let egl = &self.egl;
        let before = egl.get_current_context();
        if before == Some(self.context) {
            return Some(work());
        }
        let surfaces = (egl.get_current_surface(egl::DRAW), egl.get_current_surface(egl::READ));
        // The window's surface may be gone while it is hidden.
        if egl.make_current(self.display, self.draw, self.read, Some(self.context)).is_err() {
            egl.make_current(self.display, None, None, Some(self.context)).ok()?;
        }
        let result = work();
        egl.make_current(self.display, surfaces.0, surfaces.1, before).ok();
        Some(result)
    }
}

/// A context for one thread, with all that is needed to make more like it.
struct Share {
    egl: Arc<Egl>,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
}
unsafe impl Send for Share {}

impl Share {
    /// A further context that shares textures with `with`.
    fn new(egl: &Arc<Egl>, display: egl::Display, config: egl::Config, with: Option<egl::Context>) -> Result<Self> {
        const CONTEXT_MINOR: egl::Int = 0x30FB;
        egl.bind_api(egl::OPENGL_API).map_err(text)?;
        // Headset software needs a recent desktop context to exchange images.
        let context = egl.create_context(display, config, with, &[egl::CONTEXT_CLIENT_VERSION, 4, CONTEXT_MINOR, 3, egl::NONE]).map_err(text)?;
        Ok(Self { egl: egl.clone(), display, config, context })
    }

    /// One context on every graphics chip in this computer.
    fn on_every_chip(egl: &Arc<Egl>) -> Vec<Self> {
        type QueryDevices = extern "system" fn(i32, *mut *mut c_void, *mut i32) -> u32;
        type PlatformDisplay = extern "system" fn(u32, *mut c_void, *const i32) -> *mut c_void;
        const PLATFORM_DEVICE: u32 = 0x313F;
        let (Some(query), Some(open)) = (egl.get_proc_address("eglQueryDevicesEXT"), egl.get_proc_address("eglGetPlatformDisplayEXT")) else { return Vec::new() };
        let (query, open) = unsafe { (std::mem::transmute::<extern "system" fn(), QueryDevices>(query), std::mem::transmute::<extern "system" fn(), PlatformDisplay>(open)) };
        let (mut devices, mut count) = ([std::ptr::null_mut(); 16], 0);
        query(16, devices.as_mut_ptr(), &mut count);
        devices[..count.clamp(0, 16) as usize]
            .iter()
            .filter_map(|device| {
                let display = open(PLATFORM_DEVICE, *device, std::ptr::null());
                if display.is_null() {
                    return None;
                }
                let display = unsafe { egl::Display::from_ptr(display) };
                egl.initialize(display).ok()?;
                let config = egl.choose_first_config(display, &[egl::SURFACE_TYPE, egl::PBUFFER_BIT, egl::RENDERABLE_TYPE, egl::OPENGL_BIT, egl::NONE]).ok()??;
                Self::new(egl, display, config, None).ok()
            })
            .collect()
    }

    fn enter(&self) -> Result<glow::Context> {
        self.egl.bind_api(egl::OPENGL_API).map_err(text)?;
        self.egl.make_current(self.display, None, None, Some(self.context)).map_err(text)?;
        Ok(unsafe { glow::Context::from_loader_function(|s| self.egl.get_proc_address(s).map_or(std::ptr::null(), |p| p as *const _)) })
    }

    fn leave(&self) {
        self.egl.make_current(self.display, None, None, None).ok();
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.egl.destroy_context(self.display, self.context).ok();
    }
}

/// Unpack frames on the headset's chip, away from the thread that must not be late.
fn carry(share: &Share, scene: &Mutex<Scene>, post: &Receiver<Parcel>, empties: &Sender<Vec<u8>>) -> Result<()> {
    let gl = share.enter()?;
    let unpack = pack::Converter::new(&gl, false)?;
    let arrived = unsafe { gl.create_texture() }?;
    let mut ring = Vec::new();
    for _ in 0..4 {
        ring.push(unsafe { gl.create_texture() }?);
    }
    let (mut now, mut size) = (0, (0, 0));
    while let Ok(p) = post.recv() {
        now = (now + 1) % ring.len();
        let area = pack::packed(p.size);
        if size != p.size {
            size = p.size;
            pack::allocate(&gl, arrived, area, true, None);
            ring.iter().for_each(|t| pack::allocate(&gl, *t, size, false, None));
        }
        let texture = ring[now];
        let ready = unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(arrived));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, area.0, area.1, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&p.pixels)));
            unpack.run(&gl, arrived, texture, size, size);
            pack::shrink(&gl, texture);
            let ready = gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0)?;
            gl.flush();
            ready
        };
        empties.send(p.pixels).ok();
        scene.lock().unwrap_or_else(|e| e.into_inner()).replace(texture, ready, p.look);
    }
    share.leave();
    Ok(())
}

/// What it takes to read frames for the other chip, in the window's context.
struct Reader {
    pack: pack::Converter,
    packed: glow::Texture,
    buffer: glow::Buffer,
    size: (i32, i32),
}

pub struct Headset {
    scene: Arc<Mutex<Scene>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Pixel buffers that came back from the other graphics chip.
    empties: Receiver<Vec<u8>>,
    reader: std::cell::RefCell<Option<Reader>>,
}

impl Headset {
    /// Start showing. The window's GL context must be current. `tell` runs on the headset's thread.
    pub fn start(window: &Window, tell: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let Window { egl, display, context, .. } = window;
        let id = egl.query_context(*display, *context, egl::CONFIG_ID).map_err(text)?;
        let config = egl.choose_first_config(*display, &[egl::CONFIG_ID, id, egl::NONE]).map_err(text)?.ok_or("no matching EGL setup")?;
        let share = Share::new(egl, *display, config, Some(*context))?;
        let (scene, stop) = (Arc::new(Mutex::new(Scene { look: (Settings::default(), 16.0 / 9.0, 70.0), ..Default::default() })), Arc::new(AtomicBool::new(false)));
        let (give_back, empties) = channel();
        let thread = {
            let (scene, stop) = (scene.clone(), stop.clone());
            std::thread::Builder::new().name("headset".into()).spawn(move || {
                let share = share;
                let result = connect(&share, &scene, &stop, &tell, &give_back);
                drop(share);
                tell(Event::Ended(result.err()));
            })
        };
        Ok(Self { scene, stop, thread: Some(thread.map_err(text)?), empties, reader: Default::default() })
    }

    /// Hand over a finished video frame. `gl` is the window's context, which must be current.
    /// `aspect` is width through height of one eye's picture, `screen` how wide the cinema screen looks in degrees.
    pub fn show(&self, gl: &glow::Context, texture: glow::Texture, size: (i32, i32), settings: Settings, aspect: f32, screen: f32) {
        let look = (settings, aspect, screen);
        let mut scene = self.lock();
        if let Some(post) = scene.post.clone() {
            drop(scene);
            if let Some(pixels) = self.read(gl, texture, size) {
                // When the last frame is still on its way, this one is skipped.
                if let Err(TrySendError::Full(p)) = post.try_send(Parcel { size, pixels, look }) {
                    self.lock().look = p.look;
                }
            }
            return;
        }
        // The lock stays held, so a change to the other chip cannot come in between.
        pack::shrink(gl, texture);
        unsafe {
            if let Ok(ready) = gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) {
                // Without this the other context could wait for ever.
                gl.flush();
                scene.replace(texture, ready, look);
            }
        }
    }

    /// The packed pixels of a texture, by way of a pixel buffer, which is several times faster than without.
    fn read(&self, gl: &glow::Context, texture: glow::Texture, size: (i32, i32)) -> Option<Vec<u8>> {
        let mut reader = self.reader.borrow_mut();
        if reader.is_none() {
            *reader = Some(unsafe { Reader { pack: pack::Converter::new(gl, true).ok()?, packed: gl.create_texture().ok()?, buffer: gl.create_buffer().ok()?, size: (0, 0) } });
        }
        let r = reader.as_mut()?;
        let area = pack::packed(size);
        let bytes = (area.0 * area.1) as usize;
        if r.size != size {
            r.size = size;
            pack::allocate(gl, r.packed, area, true, None);
        }
        let mut pixels = self.empties.try_recv().unwrap_or_default();
        pixels.clear();
        unsafe {
            let before = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            r.pack.run(gl, texture, r.packed, area, size);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(r.buffer));
            gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, bytes as i32, glow::STREAM_READ);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(0, 0, area.0, area.1, glow::RED, glow::UNSIGNED_BYTE, glow::PixelPackData::BufferOffset(0));
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            let data = gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, bytes as i32, glow::MAP_READ_BIT);
            if !data.is_null() {
                pixels.extend_from_slice(std::slice::from_raw_parts(data, bytes));
                gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, before);
        }
        (pixels.len() == bytes).then_some(pixels)
    }

    /// Give back what [`Headset::show`] made in the window's context, which must be current.
    pub fn clean(&self, gl: &glow::Context) {
        if let Some(r) = self.reader.take() {
            unsafe {
                r.pack.destroy(gl);
                gl.delete_texture(r.packed);
                gl.delete_buffer(r.buffer);
            }
        }
    }

    /// Ask it to end. [`Event::Ended`] follows when it has.
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// Show this line of text, which `paint` turns into a picture when it is a new one.
    pub fn words(&self, text: &str, paint: impl FnOnce(&str) -> Option<Words>) {
        if self.lock().text == text {
            return;
        }
        let words = paint(text);
        let mut s = self.lock();
        (s.text, s.words, s.words_changed) = (text.into(), words, true);
    }

    /// Put the middle of the picture where the wearer looks now.
    pub fn recenter(&self) {
        self.lock().recenter = true;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Scene> {
        self.scene.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Headset {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        let Some(thread) = self.thread.take() else { return };
        // Headset software that hangs must not take the player with it.
        let patience = Instant::now() + Duration::from_secs(4);
        while !thread.is_finished() && Instant::now() < patience {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            thread.join().ok();
        }
    }
}

/// Images the headset software gave us to draw into.
struct Target {
    chain: xr::Swapchain<xr::OpenGL>,
    images: Vec<u32>,
    size: (i32, i32),
}

const SRGB8_ALPHA8: u32 = 0x8C43;
const RGBA8: u32 = 0x8058;

impl Target {
    fn new(session: &xr::Session<xr::OpenGL>, width: u32, height: u32) -> Result<Self> {
        let formats = session.enumerate_swapchain_formats().map_err(text)?;
        // Video colors are stored with the screen curve, which is what an sRGB image holds.
        let format = [SRGB8_ALPHA8, RGBA8].into_iter().find(|f| formats.contains(f)).ok_or("the headset offers no usable image format")?;
        let chain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::SAMPLED | xr::SwapchainUsageFlags::TRANSFER_DST,
                format,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(text)?;
        let images = chain.enumerate_images().map_err(text)?;
        Ok(Self { chain, images, size: (width as i32, height as i32) })
    }

    /// Let `draw` fill the next image.
    fn fill(&mut self, draw: impl FnOnce(glow::Texture)) -> Result<()> {
        let i = self.chain.acquire_image().map_err(text)?;
        self.chain.wait_image(xr::Duration::INFINITE).map_err(text)?;
        if let Some(name) = self.images.get(i as usize).and_then(|n| std::num::NonZeroU32::new(*n)) {
            draw(glow::NativeTexture(name));
        }
        self.chain.release_image().map_err(text)
    }

    fn part(&self) -> xr::SwapchainSubImage<'_, xr::OpenGL> {
        xr::SwapchainSubImage::new().swapchain(&self.chain).image_rect(xr::Rect2Di { offset: xr::Offset2Di { x: 0, y: 0 }, extent: xr::Extent2Di { width: self.size.0, height: self.size.1 } })
    }
}

/// Open a session on our EGL context. The bindings have no call for this pair of extensions.
fn open(instance: &xr::Instance, system: xr::SystemId, share: &Share) -> Result<(xr::Session<xr::OpenGL>, xr::FrameWaiter, xr::FrameStream<xr::OpenGL>)> {
    // The runtime insists on being asked, and refuses the session otherwise.
    instance.graphics_requirements::<xr::OpenGL>(system).map_err(text)?;
    let library = unsafe { libloading() }?;
    let binding = xr::sys::GraphicsBindingEGLMNDX { ty: xr::sys::GraphicsBindingEGLMNDX::TYPE, next: std::ptr::null(), get_proc_address: Some(library), display: share.display.as_ptr(), config: share.config.as_ptr(), context: share.context.as_ptr() };
    let info = xr::sys::SessionCreateInfo { ty: xr::sys::SessionCreateInfo::TYPE, next: (&raw const binding).cast(), create_flags: Default::default(), system_id: system };
    let mut raw = <xr::sys::Session as xr::sys::Handle>::NULL;
    let code = unsafe { (instance.fp().create_session)(instance.as_raw(), &info, &mut raw) };
    if code.into_raw() < 0 {
        return Err(format!("the headset software refused this graphics card connection ({code})"));
    }
    Ok(unsafe { xr::Session::from_raw(instance.clone(), raw, Box::new(())) })
}

/// The address of EGL's own function lookup.
unsafe fn libloading() -> Result<xr::sys::pfn::EglGetProcAddressMNDX> {
    unsafe extern "C" {
        fn dlopen(name: *const std::ffi::c_char, flags: i32) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
    }
    const RTLD_NOW: i32 = 2;
    let f = unsafe { dlsym(dlopen(c"libEGL.so.1".as_ptr(), RTLD_NOW), c"eglGetProcAddress".as_ptr()) };
    if f.is_null() { Err("EGL is missing".into()) } else { Ok(unsafe { std::mem::transmute::<*mut c_void, xr::sys::pfn::EglGetProcAddressMNDX>(f) }) }
}

fn connect(share: &Share, scene: &Arc<Mutex<Scene>>, stop: &AtomicBool, tell: &impl Fn(Event), empties: &Sender<Vec<u8>>) -> Result<()> {
    let entry = unsafe { xr::Entry::load() }.map_err(|_| "OpenXR is not installed (package openxr)")?;
    let offered = entry.enumerate_extensions().map_err(|_| "no headset software is running, such as SteamVR, Monado or WiVRn")?;
    if !offered.khr_opengl_enable || !offered.mndx_egl_enable {
        return Err("this headset software cannot take pictures from OpenGL through EGL. Monado and WiVRn can".into());
    }
    let mut want = xr::ExtensionSet::default();
    (want.khr_opengl_enable, want.mndx_egl_enable) = (true, true);
    let app = xr::ApplicationInfo { application_name: "TopPlayer", application_version: 1, engine_name: "TopPlayer", engine_version: 1, api_version: xr::Version::new(1, 0, 0) };
    let instance = entry.create_instance(&app, &want, &[]).map_err(|e| format!("the headset software did not start ({e})"))?;
    let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY).map_err(|_| "no headset is connected")?;
    let name = instance.system_properties(system).map_err(text)?.system_name;
    if let Some(done) = run(&instance, system, &name, share, scene, stop, tell, || Ok(())) {
        return done;
    }
    // The window's graphics chip is not the headset's. Look for the right one.
    for other in Share::on_every_chip(&share.egl) {
        let start = || {
            let (post, parcels) = sync_channel(1);
            let helper = Share::new(&other.egl, other.display, other.config, Some(other.context))?;
            let (inner, empties) = (scene.clone(), empties.clone());
            std::thread::Builder::new()
                .name("headset frames".into())
                .spawn(move || {
                    let helper = helper;
                    if let Err(e) = carry(&helper, &inner, &parcels, &empties) {
                        eprintln!("headset frames: {e}");
                    }
                })
                .map_err(text)?;
            let mut s = scene.lock().unwrap_or_else(|e| e.into_inner());
            // Textures of the window mean nothing here.
            (s.picture, s.old, s.post) = (None, Vec::new(), Some(post));
            Ok(())
        };
        let done = run(&instance, system, &name, &other, scene, stop, tell, start);
        if let Some(done) = done {
            scene.lock().unwrap_or_else(|e| e.into_inner()).post = None;
            return done;
        }
    }
    Err("none of the graphics chips here can draw for this headset".into())
}

/// Draw until the end. Nothing comes back when the headset is on another graphics chip.
/// `start` runs once it is sure that this is the right one.
#[allow(clippy::too_many_arguments)]
fn run(instance: &xr::Instance, system: xr::SystemId, name: &str, share: &Share, scene: &Mutex<Scene>, stop: &AtomicBool, tell: &impl Fn(Event), start: impl FnOnce() -> Result<()>) -> Option<Result<()>> {
    let gl = match share.enter() {
        Ok(gl) => gl,
        Err(e) => return Some(Err(e)),
    };
    let result = (|| {
        let session = open(instance, system, share)?;
        let shapes = instance.enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO).map_err(text)?;
        let eyes = shapes.iter().take(2).map(|v| Target::new(&session.0, v.recommended_image_rect_width, v.recommended_image_rect_height)).collect::<Result<Vec<_>>>()?;
        let fbo = unsafe { gl.create_framebuffer() }?;
        // Images from another graphics chip arrive without memory behind them.
        let usable = eyes.iter().flat_map(|e| &e.images).all(|name| unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, std::num::NonZeroU32::new(*name).map(glow::NativeTexture), 0);
            gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE
        });
        if !usable {
            return Ok(false);
        }
        start()?;
        show(instance, name, &gl, session, eyes, fbo, scene, stop, tell).map(|()| true)
    })();
    share.leave();
    match result {
        Ok(false) => None,
        Ok(true) => Some(Ok(())),
        Err(e) => Some(Err(e)),
    }
}

#[allow(clippy::too_many_arguments)]
fn show(
    instance: &xr::Instance,
    name: &str,
    gl: &glow::Context,
    (session, mut waiter, mut stream): (xr::Session<xr::OpenGL>, xr::FrameWaiter, xr::FrameStream<xr::OpenGL>),
    mut eyes: Vec<Target>,
    fbo: glow::Framebuffer,
    scene: &Mutex<Scene>,
    stop: &AtomicBool,
    tell: &impl Fn(Event),
) -> Result<()> {
    let lock = || scene.lock().unwrap_or_else(|e| e.into_inner());
    let renderer = unsafe { Renderer::new(gl) }?;
    // One button: play and pause.
    let actions = instance.create_action_set("player", "Player", 0).map_err(text)?;
    let select = actions.create_action::<bool>("select", "Play or pause", &[]).map_err(text)?;
    for (profile, paths) in [
        ("/interaction_profiles/khr/simple_controller", ["/user/hand/left/input/select/click", "/user/hand/right/input/select/click"]),
        ("/interaction_profiles/oculus/touch_controller", ["/user/hand/left/input/trigger/value", "/user/hand/right/input/trigger/value"]),
        ("/interaction_profiles/valve/index_controller", ["/user/hand/left/input/trigger/click", "/user/hand/right/input/trigger/click"]),
    ] {
        let bindings = paths.iter().filter_map(|p| instance.string_to_path(p).ok()).map(|p| xr::Binding::new(&select, p)).collect::<Vec<_>>();
        if let Ok(profile) = instance.string_to_path(profile) {
            instance.suggest_interaction_profile_bindings(profile, &bindings).ok();
        }
    }
    session.attach_action_sets(&[&actions]).map_err(text)?;

    let stereo = xr::ViewConfigurationType::PRIMARY_STEREO;
    let mut space = session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY).map_err(text)?;
    let head = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY).map_err(text)?;
    let mut words: Option<(Target, f32)> = None;
    let mut storage = xr::EventDataBuffer::new();
    let (mut running, mut pressed, mut drawn) = (false, false, 0u32);
    let mut waited: Option<glow::Fence> = None;
    let mut leaving: Option<Instant> = None;
    let shot = std::env::var_os("TOPPLAYER_HEADSET_SHOT");

    loop {
        while let Some(event) = instance.poll_event(&mut storage).map_err(text)? {
            use xr::Event::*;
            match event {
                SessionStateChanged(e) => match e.state() {
                    xr::SessionState::READY => {
                        session.begin(stereo).map_err(text)?;
                        running = true;
                        tell(Event::Started(name.into()));
                    }
                    xr::SessionState::STOPPING => {
                        session.end().map_err(text)?;
                        running = false;
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => return Ok(()),
                    _ => {}
                },
                InstanceLossPending(_) => return Err("the headset software stopped".into()),
                _ => {}
            }
        }
        if stop.load(Relaxed) {
            // Leaving politely takes a few turns of this loop. A stopped session ends at once.
            if !running || leaving.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
                return Ok(());
            }
            if leaving.is_none() {
                leaving = Some(Instant::now());
                session.request_exit().ok();
            }
        }
        if !running {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        if session.sync_actions(&[(&actions).into()]).is_ok() && let Ok(state) = select.state(&session, xr::Path::NULL) {
            let now = state.is_active && state.current_state;
            if now && !pressed {
                tell(Event::Select);
            }
            pressed = now;
        }

        let frame = waiter.wait().map_err(text)?;
        stream.begin().map_err(text)?;
        let time = frame.predicted_display_time;
        if !frame.should_render {
            stream.end(time, xr::EnvironmentBlendMode::OPAQUE, &[]).map_err(text)?;
            continue;
        }
        if std::mem::take(&mut lock().recenter) && let Ok(now) = head.locate(&session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY).map_err(text)?, time) {
            space = session.create_reference_space(xr::ReferenceSpaceType::LOCAL, level(now.pose)).map_err(text)?;
        }
        let (_, views) = session.locate_views(stereo, time, &space).map_err(text)?;

        // Take what is needed and let go of the lock before drawing.
        let (texture, (settings, aspect, screen), fence, old) = {
            let mut s = lock();
            let fence = s.picture.as_ref().map(|p| p.ready).filter(|f| waited != Some(*f));
            // The fence in use stays until a newer one is waited for.
            let old: Vec<_> = std::mem::take(&mut s.old).into_iter().filter(|f| waited != Some(*f)).collect();
            (s.picture.as_ref().map(|p| p.texture), s.look, fence, old)
        };
        unsafe {
            if let Some(f) = fence {
                gl.wait_sync(f, 0, glow::TIMEOUT_IGNORED);
                if let Some(done) = waited.replace(f) {
                    gl.delete_sync(done);
                }
            }
            old.into_iter().for_each(|f| gl.delete_sync(f));
        }

        const DISTANCE: f32 = 3.0;
        let width = 2.0 * DISTANCE * (screen.to_radians() / 2.0).tan();
        let mut pixels = Vec::new();
        for (i, (target, view)) in eyes.iter_mut().zip(&views).enumerate() {
            let (w, h) = target.size;
            let (p, q) = (view.pose.position, view.pose.orientation);
            let eye = EyeView {
                eye: i,
                angles: [view.fov.angle_left, view.fov.angle_right, view.fov.angle_down, view.fov.angle_up],
                turn: [q.x, q.y, q.z, q.w],
                position: [p.x, p.y, p.z],
                screen: [width, width / aspect.max(0.1), DISTANCE],
            };
            target.fill(|image| unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(image), 0);
                gl.disable(glow::FRAMEBUFFER_SRGB);
                match texture {
                    Some(t) => renderer.draw_eye(gl, t, [0, 0, w, h], &settings, &eye),
                    None => {
                        gl.clear_color(0.0, 0.0, 0.0, 1.0);
                        gl.clear(glow::COLOR_BUFFER_BIT);
                    }
                }
                if shot.is_some() && drawn == 60 {
                    let mut rgba = vec![0; (w * h * 4) as usize];
                    gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
                    pixels.push((w, h, rgba));
                }
                gl.flush();
            })?;
        }
        if let Some(path) = shot.as_ref().filter(|_| !pixels.is_empty()) {
            save(path, &pixels);
        }
        if texture.is_some() {
            drawn += 1;
        }

        let new = {
            let mut s = lock();
            std::mem::take(&mut s.words_changed).then(|| s.words.clone())
        };
        if let Some(new) = new {
            if let (Some(path), Some(t)) = (&shot, &new) {
                let mut data = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", t.width, t.height).into_bytes();
                data.extend(&t.pixels);
                std::fs::write(std::path::Path::new(path).with_extension("pam"), data).ok();
            }
            words = new.map(|t| write(&session, gl, &t).map(|target| (target, t.width as f32 / t.height as f32))).transpose()?;
        }

        let projected: Vec<_> = eyes.iter().zip(&views).map(|(target, view)| xr::CompositionLayerProjectionView::new().pose(view.pose).fov(view.fov).sub_image(target.part())).collect();
        let picture = xr::CompositionLayerProjection::new().space(&space).views(&projected);
        // Words stay under the cinema screen, or in front of the eyes when the film is all around.
        let flat = settings.projection == Projection::Flat;
        let words = words.as_ref().map(|(target, shape)| {
            let distance = if flat { DISTANCE - 0.05 } else { 2.0 };
            let tall = if flat { width / aspect.max(0.1) * 0.5 } else { 0.7 };
            let wide = if flat { width * 0.9 } else { 1.8 };
            let height = wide / shape;
            let pose = xr::Posef { orientation: xr::Quaternionf::IDENTITY, position: xr::Vector3f { x: 0.0, y: -tall + height * 0.6, z: -distance } };
            xr::CompositionLayerQuad::new()
                .space(if flat { &space } else { &head })
                .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
                .eye_visibility(xr::EyeVisibility::BOTH)
                .sub_image(target.part())
                .pose(pose)
                .size(xr::Extent2Df { width: wide, height })
        });
        let mut layers: Vec<&xr::CompositionLayerBase<'_, xr::OpenGL>> = vec![&picture];
        layers.extend(words.as_ref().map(|w| &**w));
        stream.end(time, xr::EnvironmentBlendMode::OPAQUE, &layers).map_err(text)?;
    }
}

/// Keep the direction and place of a head, but not its tilt.
fn level(p: xr::Posef) -> xr::Posef {
    let q = p.orientation;
    let half = (2.0 * (q.w * q.y + q.x * q.z)).atan2(1.0 - 2.0 * (q.y * q.y + q.x * q.x)) / 2.0;
    xr::Posef { orientation: xr::Quaternionf { x: 0.0, y: half.sin(), z: 0.0, w: half.cos() }, position: p.position }
}

/// Upload a line of words into an image of its own.
fn write(session: &xr::Session<xr::OpenGL>, gl: &glow::Context, words: &Words) -> Result<Target> {
    let mut target = Target::new(session, words.width, words.height)?;
    // GL's first row is the lowest.
    let rows: Vec<u8> = words.pixels.chunks((words.width * 4) as usize).rev().flatten().copied().collect();
    target.fill(|image| unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(image));
        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, words.width as i32, words.height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rows)));
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.flush();
    })?;
    Ok(target)
}

/// Both eyes next to each other in one picture file, for tests.
fn save(path: &std::ffi::OsStr, eyes: &[(i32, i32, Vec<u8>)]) {
    let (w, h) = (eyes[0].0 as usize, eyes[0].1 as usize);
    let mut data = format!("P6\n{} {h}\n255\n", w * eyes.len()).into_bytes();
    for y in (0..h).rev() {
        for (_, _, rgba) in eyes {
            data.extend(rgba[y * w * 4..(y + 1) * w * 4].chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        }
    }
    std::fs::write(path, data).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recentering_keeps_only_the_direction() {
        let half = |d: f32| (d.to_radians() / 2.0).sin_cos();
        let ((ys, yc), (ps, pc)) = (half(40.0), half(25.0));
        let tilted = xr::Posef { orientation: xr::Quaternionf { x: yc * ps, y: ys * pc, z: -ys * ps, w: yc * pc }, position: xr::Vector3f { x: 1.0, y: 2.0, z: 3.0 } };
        let flat = level(tilted);
        assert!((flat.orientation.y - ys).abs() < 1e-5 && (flat.orientation.w - yc).abs() < 1e-5, "{:?}", flat.orientation);
        assert_eq!((flat.orientation.x, flat.position.y), (0.0, 2.0));
    }
}
