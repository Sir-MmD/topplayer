//! The graphics connection on Linux, through EGL.

use crate::{Result, text};
use khronos_egl as egl;
use openxr as xr;
use std::ffi::c_void;
use std::sync::Arc;

pub type Egl = egl::DynamicInstance<egl::EGL1_4>;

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

    /// A context for the headset's thread.
    pub fn share(&self) -> Result<Share> {
        let id = self.egl.query_context(self.display, self.context, egl::CONFIG_ID).map_err(text)?;
        let config = self.egl.choose_first_config(self.display, &[egl::CONFIG_ID, id, egl::NONE]).map_err(text)?.ok_or("no matching EGL setup")?;
        Share::new(&self.egl, self.display, config, Some(self.context))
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
pub struct Share {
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

    /// A further context on the same chip.
    pub fn another(&self) -> Result<Self> {
        Self::new(&self.egl, self.display, self.config, Some(self.context))
    }

    /// One context on every graphics chip in this computer.
    pub fn on_every_chip(&self) -> Vec<Self> {
        Self::everywhere(&self.egl)
    }

    pub fn everywhere(egl: &Arc<Egl>) -> Vec<Self> {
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

    pub fn enter(&self) -> Result<glow::Context> {
        self.egl.bind_api(egl::OPENGL_API).map_err(text)?;
        self.egl.make_current(self.display, None, None, Some(self.context)).map_err(text)?;
        Ok(unsafe { glow::Context::from_loader_function(|s| self.egl.get_proc_address(s).map_or(std::ptr::null(), |p| p as *const _)) })
    }

    pub fn leave(&self) {
        self.egl.make_current(self.display, None, None, None).ok();
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.egl.destroy_context(self.display, self.context).ok();
    }
}

pub fn entry() -> Result<xr::Entry> {
    unsafe { xr::Entry::load() }.map_err(|_| "OpenXR is not installed (package openxr)".into())
}

/// The extensions to ask for, when the headset software has them.
pub fn extensions(offered: &xr::ExtensionSet) -> Result<xr::ExtensionSet> {
    if !offered.khr_opengl_enable || !offered.mndx_egl_enable {
        return Err("this headset software cannot take pictures from OpenGL through EGL. Monado and WiVRn can".into());
    }
    let mut want = xr::ExtensionSet::default();
    (want.khr_opengl_enable, want.mndx_egl_enable) = (true, true);
    Ok(want)
}

/// Open a session on our EGL context. The bindings have no call for this pair of extensions.
pub fn open(instance: &xr::Instance, system: xr::SystemId, share: &Share) -> Result<(xr::Session<xr::OpenGL>, xr::FrameWaiter, xr::FrameStream<xr::OpenGL>)> {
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

