//! The graphics connection on Windows, through WGL.

use crate::{Result, text};
use openxr as xr;
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows_sys::Win32::Graphics::OpenGL::{
    DescribePixelFormat, GetPixelFormat, HGLRC, PIXELFORMATDESCRIPTOR, SetPixelFormat, wglDeleteContext, wglGetCurrentContext, wglGetCurrentDC, wglGetProcAddress, wglMakeCurrent,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

/// The window's GL connection, to draw while the window itself is hidden.
pub struct Window {
    device: HDC,
    context: HGLRC,
}

impl Window {
    /// The connection that is current now.
    pub fn current() -> Option<Self> {
        let (device, context) = unsafe { (wglGetCurrentDC(), wglGetCurrentContext()) };
        (!device.is_null() && !context.is_null()).then_some(Self { device, context })
    }

    /// A context for the headset's thread.
    pub fn share(&self) -> Result<Share> {
        Share::new(self.device, self.context)
    }

    /// Run something with this connection current, on the thread it came from, and put back what was current before.
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        let before = unsafe { (wglGetCurrentDC(), wglGetCurrentContext()) };
        if before.1 == self.context {
            return Some(work());
        }
        if unsafe { wglMakeCurrent(self.device, self.context) } == 0 {
            return None;
        }
        let result = work();
        unsafe { wglMakeCurrent(before.0, before.1) };
        Some(result)
    }
}

/// A context for one thread, on an unseen window of its own, because Windows ties contexts to windows.
pub struct Share {
    window: HWND,
    device: HDC,
    context: HGLRC,
}
unsafe impl Send for Share {}

impl Share {
    /// `device` gives the kind of window, `with` the context to share textures with.
    fn new(device: HDC, with: HGLRC) -> Result<Self> {
        type Create = unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC;
        const MAJOR: i32 = 0x2091;
        const MINOR: i32 = 0x2092;
        const PROFILE: i32 = 0x9126;
        const CORE: i32 = 1;
        let fail = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
        unsafe {
            let create = wglGetProcAddress(c"wglCreateContextAttribsARB".as_ptr().cast()).ok_or("the graphics driver is too old for a headset")?;
            let create = std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create);
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 8, 8, null_mut(), null_mut(), null_mut(), null());
            if window.is_null() {
                return Err(fail("window"));
            }
            let mut new = Self { window, device: GetDC(window), context: null_mut() };
            let (format, mut about) = (GetPixelFormat(device), std::mem::zeroed::<PIXELFORMATDESCRIPTOR>());
            DescribePixelFormat(device, format, size_of::<PIXELFORMATDESCRIPTOR>() as u32, &raw mut about);
            if SetPixelFormat(new.device, format, &raw const about) == 0 {
                return Err(fail("pixel format"));
            }
            // Headset software needs a recent context to exchange images.
            new.context = create(new.device, with, [MAJOR, 4, MINOR, 3, PROFILE, CORE, 0].as_ptr());
            if new.context.is_null() { Err(fail("graphics context")) } else { Ok(new) }
        }
    }

    /// A further context on the same chip.
    pub fn another(&self) -> Result<Self> {
        Self::new(self.device, self.context)
    }

    /// Windows itself moves programs to the chip that has the headset, so there is no other to try.
    pub fn on_every_chip(&self) -> Vec<Self> {
        Vec::new()
    }

    pub fn enter(&self) -> Result<glow::Context> {
        if unsafe { wglMakeCurrent(self.device, self.context) } == 0 {
            return Err(text(std::io::Error::last_os_error()));
        }
        let old = unsafe { LoadLibraryA(c"opengl32.dll".as_ptr().cast()) };
        // Functions from before OpenGL 1.2 come from the system library, all others from the driver.
        let find = |name: &CStr| unsafe {
            let new = wglGetProcAddress(name.as_ptr().cast()).map_or(0, |f| f as usize);
            if [0, 1, 2, 3, usize::MAX].contains(&new) { GetProcAddress(old, name.as_ptr().cast()).map_or(null(), |f| f as *const c_void) } else { new as *const c_void }
        };
        Ok(unsafe { glow::Context::from_loader_function_cstr(find) })
    }

    pub fn leave(&self) {
        unsafe { wglMakeCurrent(null_mut(), null_mut()) };
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        unsafe {
            wglDeleteContext(self.context);
            ReleaseDC(self.window, self.device);
            // Only works on the thread that made it. The others leave it to the end of the program.
            DestroyWindow(self.window);
        }
    }
}

/// The part of OpenXR that finds the headset software is built in.
pub fn entry() -> Result<xr::Entry> {
    Ok(xr::Entry::linked())
}

/// The extensions to ask for, when the headset software has them.
pub fn extensions(offered: &xr::ExtensionSet) -> Result<xr::ExtensionSet> {
    if !offered.khr_opengl_enable {
        return Err("this headset software cannot take pictures from OpenGL".into());
    }
    let mut want = xr::ExtensionSet::default();
    want.khr_opengl_enable = true;
    Ok(want)
}

pub fn open(instance: &xr::Instance, system: xr::SystemId, share: &Share) -> Result<(xr::Session<xr::OpenGL>, xr::FrameWaiter, xr::FrameStream<xr::OpenGL>)> {
    // The runtime insists on being asked, and refuses the session otherwise.
    instance.graphics_requirements::<xr::OpenGL>(system).map_err(text)?;
    let info = xr::opengl::SessionCreateInfo::Windows { h_dc: share.device as _, h_glrc: share.context as _ };
    unsafe { instance.create_session::<xr::OpenGL>(system, &info) }.map_err(|e| format!("the headset software refused this graphics card connection ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glow::HasContext;
    use windows_sys::Win32::Graphics::OpenGL::{ChoosePixelFormat, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, wglCreateContext};

    /// The headset's thread must see the textures that the window's thread makes.
    #[test]
    fn threads_share_textures() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        unsafe {
            let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 64, 64, null_mut(), null_mut(), null_mut(), null());
            let device = GetDC(window);
            let mut want = std::mem::zeroed::<PIXELFORMATDESCRIPTOR>();
            (want.nSize, want.nVersion, want.cColorBits, want.iPixelType) = (size_of::<PIXELFORMATDESCRIPTOR>() as u16, 1, 32, PFD_TYPE_RGBA);
            want.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
            assert_ne!(SetPixelFormat(device, ChoosePixelFormat(device, &want), &want), 0);
            let context = wglCreateContext(device);
            assert_ne!(wglMakeCurrent(device, context), 0);

            let main = Window::current().unwrap();
            let share = main.share().unwrap();
            let gl = share.enter().unwrap();
            let texture = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 2, 2, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&[77; 16])));
            gl.finish();
            // Back in the window's context, and seen from another thread.
            assert_eq!(main.run(|| wglGetCurrentContext() == context), Some(true));
            assert_eq!(wglGetCurrentContext(), share.context);
            share.leave();
            let seen = std::thread::spawn(move || {
                let share = share;
                let gl = share.enter().unwrap();
                let mut pixels = [0; 16];
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.get_tex_image(glow::TEXTURE_2D, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
                share.leave();
                pixels
            });
            assert_eq!(seen.join().unwrap(), [77; 16]);
        }
    }
}
