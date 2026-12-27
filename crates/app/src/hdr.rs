//! A picture layer under the window that carries HDR.
//!
//! The window toolkit only draws 8-bit SDR. So an HDR film gets a Wayland surface of its own, with
//! 10 bits per color and marked as PQ in BT.2020 colors, right below the window. The window leaves
//! a hole where the video goes. Both surfaces change together, because the lower one waits for the
//! window's own next frame.

use glow::HasContext;
use khronos_egl as egl;
use std::ffi::c_void;
use topplayer_vr::Renderer;
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry, wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_feedback_v1::{Event as FeedbackEvent, WpColorManagementSurfaceFeedbackV1 as Feedback},
    wp_color_management_surface_v1::WpColorManagementSurfaceV1 as ColorSurface,
    wp_color_manager_v1::{Event as ManagerEvent, Feature, Primaries, RenderIntent, TransferFunction, WpColorManagerV1 as Manager},
    wp_image_description_creator_params_v1::WpImageDescriptionCreatorParamsV1 as Creator,
    wp_image_description_info_v1::{Event as InfoEvent, WpImageDescriptionInfoV1 as Info},
    wp_image_description_v1::{Event as DescriptionEvent, WpImageDescriptionV1 as Description},
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};

type Egl = egl::DynamicInstance<egl::EGL1_4>;

pub const DESKTOP: &str = "This desktop does not take HDR pictures";
const DRIVER: &str = "The graphics driver cannot draw HDR pictures";

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// What the screen can show, in nits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub peak: f32,
    /// How bright the white of normal windows is.
    pub white: f32,
}

impl Range {
    pub fn is_hdr(self) -> bool {
        self.white > 0.0 && self.peak > self.white * 1.05
    }

    /// The brightest value a film may use. The desktop shows a film's paper white, 203 nits, as
    /// bright as the white of other windows, so the room above it shrinks or grows with that.
    pub fn film_peak(self) -> f32 {
        (self.peak * 203.0 / self.white).clamp(203.0, 10000.0)
    }
}

#[derive(Default)]
struct State {
    features: Vec<Feature>,
    curves: Vec<TransferFunction>,
    primaries: Vec<Primaries>,
    manager: Option<Manager>,
    reading: Range,
    screen: Option<Range>,
    /// Whether our own description was accepted.
    accepted: Option<bool>,
}

/// Which description an event belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Screen,
    Ours,
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Manager, ()> for State {
    fn event(s: &mut Self, _: &Manager, event: ManagerEvent, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ManagerEvent::SupportedFeature { feature: WEnum::Value(f) } => s.features.push(f),
            ManagerEvent::SupportedTfNamed { tf: WEnum::Value(t) } => s.curves.push(t),
            ManagerEvent::SupportedPrimariesNamed { primaries: WEnum::Value(p) } => s.primaries.push(p),
            _ => {}
        }
    }
}

impl Dispatch<Feedback, ()> for State {
    fn event(_: &mut Self, feedback: &Feedback, event: FeedbackEvent, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        // The window moved to another screen, or the screen's settings changed.
        if matches!(event, FeedbackEvent::PreferredChanged { .. } | FeedbackEvent::PreferredChanged2 { .. }) {
            feedback.get_preferred_parametric(queue, Of::Screen);
        }
    }
}

impl Dispatch<Description, Of> for State {
    fn event(s: &mut Self, description: &Description, event: DescriptionEvent, of: &Of, _: &Connection, queue: &QueueHandle<Self>) {
        let ready = !matches!(event, DescriptionEvent::Failed { .. });
        match of {
            Of::Ours => s.accepted = Some(ready),
            Of::Screen if ready => {
                description.get_information(queue, ());
                description.destroy();
            }
            Of::Screen => description.destroy(),
        }
    }
}

impl Dispatch<Info, ()> for State {
    fn event(s: &mut Self, _: &Info, event: InfoEvent, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            InfoEvent::Luminances { max_lum, reference_lum, .. } => {
                s.reading.white = reference_lum as f32;
                s.reading.peak = s.reading.peak.max(max_lum.min(reference_lum) as f32);
            }
            InfoEvent::TargetLuminance { max_lum, .. } => s.reading.peak = max_lum as f32,
            InfoEvent::Done => s.screen = Some(std::mem::take(&mut s.reading)),
            _ => {}
        }
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlSubcompositor);
delegate_noop!(State: WlSubsurface);
delegate_noop!(State: WlRegion);
delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: ColorSurface);
delegate_noop!(State: Creator);
delegate_noop!(State: ignore WlSurface);

/// The window's connection to the desktop, as raw `wl_display` and `wl_surface` pointers.
#[derive(Clone, Copy)]
pub struct Place {
    pub display: *mut c_void,
    pub surface: *mut c_void,
}

struct Drawing {
    context: egl::Context,
    surface: egl::Surface,
    renderer: Renderer,
}

pub struct Layer {
    state: State,
    queue: EventQueue<State>,
    connection: Connection,
    compositor: WlCompositor,
    feedback: Feedback,
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    color: ColorSurface,
    /// The brightness limit the desktop was told.
    told: u32,
    size: (i32, i32),
    shown: bool,
    // Goes before the surface it belongs to.
    native: wayland_egl::WlEglSurface,
    egl: Egl,
    display: egl::Display,
    drawing: Option<Drawing>,
}

impl Layer {
    /// # Safety
    /// `place` must hold the live window whose GL context is current now, and outlive the layer.
    pub unsafe fn new(gl: &glow::Context, place: Place) -> Result<Self, String> {
        let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(place.display.cast()) });
        let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(text)?;
        let handle = queue.handle();
        let compositor: WlCompositor = globals.bind(&handle, 1..=4, ()).map_err(text)?;
        let under: WlSubcompositor = globals.bind(&handle, 1..=1, ()).map_err(text)?;
        let viewporter: WpViewporter = globals.bind(&handle, 1..=1, ()).map_err(text)?;
        let manager: Manager = globals.bind(&handle, 1..=2, ()).map_err(|_| DESKTOP.to_string())?;
        let mut state = State { manager: Some(manager.clone()), ..State::default() };
        queue.roundtrip(&mut state).map_err(text)?;
        if !(state.features.contains(&Feature::Parametric) && state.curves.contains(&TransferFunction::St2084Pq) && state.primaries.contains(&Primaries::Bt2020)) {
            return Err(DESKTOP.into());
        }

        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), place.surface.cast()) }.map_err(text)?;
        let window = WlSurface::from_id(&connection, id).map_err(text)?;
        let feedback = manager.get_surface_feedback(&window, &handle, ());
        feedback.get_preferred_parametric(&handle, Of::Screen);

        let surface = compositor.create_surface(&handle, ());
        // Clicks belong to the window above.
        let nothing = compositor.create_region(&handle, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        let subsurface = under.get_subsurface(&surface, &window, &handle, ());
        subsurface.place_below(&window);
        let viewport = viewporter.get_viewport(&surface, &handle, ());
        let color = manager.get_surface(&surface, &handle, ());
        let native = wayland_egl::WlEglSurface::new(surface.id(), 16, 16).map_err(text)?;

        let egl = unsafe { Egl::load_required() }.map_err(text)?;
        let display = egl.get_current_display().ok_or(DRIVER)?;
        let mut layer = Self { state, queue, connection, compositor, feedback, surface, subsurface, viewport, color, told: 0, size: (0, 0), shown: false, native, egl, display, drawing: None };
        layer.drawing = Some(unsafe { layer.prepare(gl) }?);
        // The screen's answer takes two steps: the description, then what is in it.
        for _ in 0..4 {
            layer.queue.roundtrip(&mut layer.state).map_err(text)?;
            if layer.state.screen.is_some() {
                break;
            }
        }
        Ok(layer)
    }

    /// A GL context with 10 bits per color that shares textures with the window's.
    unsafe fn prepare(&self, gl: &glow::Context) -> Result<Drawing, String> {
        const CONTEXT_MINOR: egl::Int = 0x30FB;
        let (egl, display) = (&self.egl, self.display);
        let es = gl.version().is_embedded;
        egl.bind_api(if es { egl::OPENGL_ES_API } else { egl::OPENGL_API }).map_err(text)?;
        let kind = if es { egl::OPENGL_ES3_BIT } else { egl::OPENGL_BIT };
        const COMPONENT_TYPE: egl::Int = 0x3339;
        const FLOAT: egl::Int = 0x333B;
        let size = |c: egl::Config, what| egl.get_config_attrib(display, c, what).unwrap_or(0);
        // NVIDIA's driver has no windows with 10 bits, only ones with 16-bit floats.
        let pick = |bits: egl::Int, extra: &[egl::Int]| {
            let mut wanted = vec![egl::SURFACE_TYPE, egl::WINDOW_BIT, egl::RENDERABLE_TYPE, kind, egl::RED_SIZE, bits, egl::GREEN_SIZE, bits, egl::BLUE_SIZE, bits];
            wanted.extend(extra);
            wanted.push(egl::NONE);
            let mut configs = Vec::with_capacity(256);
            egl.choose_config(display, &wanted, &mut configs).ok()?;
            configs
                .into_iter()
                .filter(|c| size(*c, egl::RED_SIZE) == bits && size(*c, egl::SAMPLES) == 0)
                .min_by_key(|c| size(*c, egl::ALPHA_SIZE) + size(*c, egl::DEPTH_SIZE) + size(*c, egl::STENCIL_SIZE))
        };
        let config = pick(10, &[]).or_else(|| pick(16, &[COMPONENT_TYPE, FLOAT])).ok_or(DRIVER)?;
        let version = if es { vec![egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE] } else { vec![egl::CONTEXT_CLIENT_VERSION, 3, CONTEXT_MINOR, 3, egl::NONE] };
        let context = egl.create_context(display, config, egl.get_current_context(), &version).map_err(text)?;
        let surface = unsafe { egl.create_window_surface(display, config, self.native.ptr().cast_mut(), None) }.map_err(|e| {
            egl.destroy_context(display, context).ok();
            text(e)
        })?;
        let renderer = self.within(context, surface, || {
            // Never wait here: the window sets the pace.
            egl.swap_interval(display, 0).ok();
            unsafe { Renderer::new(gl) }
        });
        match renderer {
            Ok(Ok(renderer)) => Ok(Drawing { context, surface, renderer }),
            Ok(Err(e)) | Err(e) => {
                egl.destroy_surface(display, surface).ok();
                egl.destroy_context(display, context).ok();
                Err(e)
            }
        }
    }

    /// Run with the layer's context current, then go back to the window's.
    fn within<T>(&self, context: egl::Context, surface: egl::Surface, work: impl FnOnce() -> T) -> Result<T, String> {
        let egl = &self.egl;
        let before = (egl.get_current_surface(egl::DRAW), egl.get_current_surface(egl::READ), egl.get_current_context());
        egl.make_current(self.display, Some(surface), Some(surface), Some(context)).map_err(text)?;
        let result = work();
        egl.make_current(self.display, before.0, before.1, before.2).map_err(text)?;
        Ok(result)
    }

    /// What the screen under the window can do now.
    pub fn screen(&mut self) -> Range {
        self.queue.dispatch_pending(&mut self.state).ok();
        self.state.screen.unwrap_or_default()
    }

    /// Tell the desktop how the picture's numbers are meant.
    fn describe(&mut self, peak: u32) -> Result<(), String> {
        if self.told == peak {
            return Ok(());
        }
        let handle = self.queue.handle();
        let manager = self.state.manager.clone().ok_or(DESKTOP)?;
        let creator = manager.create_parametric_creator(&handle, ());
        creator.set_tf_named(TransferFunction::St2084Pq);
        creator.set_primaries_named(Primaries::Bt2020);
        // The film already fits this range, so the desktop need not squeeze it again.
        if self.state.features.contains(&Feature::SetMasteringDisplayPrimaries) {
            creator.set_mastering_luminance(1, peak);
        }
        creator.set_max_cll(peak);
        self.state.accepted = None;
        let description = creator.create(&handle, Of::Ours);
        while self.state.accepted.is_none() {
            self.queue.roundtrip(&mut self.state).map_err(text)?;
        }
        if self.state.accepted == Some(true) {
            self.color.set_image_description(&description, RenderIntent::Perceptual);
            self.told = peak;
        }
        description.destroy();
        if self.told == peak { Ok(()) } else { Err(DESKTOP.into()) }
    }

    /// Draw the layer for the window's next frame. `size` is the window in pixels, `points` in the
    /// desktop's own units. `paint` runs in the layer's GL context with a cleared, black surface.
    ///
    /// # Safety
    /// The window's GL context must be current.
    pub unsafe fn draw(&mut self, gl: &glow::Context, size: (i32, i32), points: (i32, i32), peak: u32, paint: impl FnOnce(&Renderer)) -> Result<(), String> {
        self.queue.dispatch_pending(&mut self.state).map_err(text)?;
        self.describe(peak)?;
        if self.size != size {
            self.size = size;
            self.native.resize(size.0, size.1, 0, 0);
        }
        self.viewport.set_destination(points.0.max(1), points.1.max(1));
        let solid = self.compositor.create_region(&self.queue.handle(), ());
        solid.add(0, 0, points.0, points.1);
        self.surface.set_opaque_region(Some(&solid));
        solid.destroy();
        let drawing = self.drawing.as_ref().ok_or(DRIVER)?;
        // The other context may only read the frame when this one has finished it.
        let ready = unsafe { gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) }?;
        unsafe { gl.flush() };
        self.within(drawing.context, drawing.surface, || unsafe {
            gl.wait_sync(ready, 0, glow::TIMEOUT_IGNORED);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            paint(&drawing.renderer);
            if let Some(path) = std::env::var_os("TOPPLAYER_HDR_SHOT") {
                save(gl, size, &path);
            }
            self.egl.swap_buffers(self.display, drawing.surface).map_err(text)
        })??;
        unsafe { gl.delete_sync(ready) };
        self.shown = true;
        Ok(())
    }

    /// Take the layer away with the window's next frame.
    pub fn hide(&mut self) {
        if std::mem::take(&mut self.shown) {
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            self.connection.flush().ok();
        }
    }
}

/// For tests: the layer with 16 bits per color, as a PPM file.
unsafe fn save(gl: &glow::Context, (w, h): (i32, i32), path: &std::ffi::OsStr) {
    let mut pixels = vec![0u8; (w * h * 8) as usize];
    unsafe { gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_SHORT, glow::PixelPackData::Slice(Some(&mut pixels))) };
    let mut data = format!("P6\n{w} {h}\n65535\n").into_bytes();
    // PPM wants the top row first and the high byte first.
    data.extend(pixels.chunks((w * 8) as usize).rev().flat_map(|row| row.chunks(8)).flat_map(|p| [p[1], p[0], p[3], p[2], p[5], p[4]]));
    std::fs::write(path, data).ok();
}

impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(d) = self.drawing.take() {
            self.egl.destroy_surface(self.display, d.surface).ok();
            self.egl.destroy_context(self.display, d.context).ok();
        }
        self.color.destroy();
        self.viewport.destroy();
        self.feedback.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
        self.connection.flush().ok();
    }
}

#[cfg(test)]
mod tests {
    use super::Range;

    #[test]
    fn room_for_highlights() {
        assert!(!Range { peak: 200.0, white: 200.0 }.is_hdr());
        assert!(!Range::default().is_hdr());
        let screen = Range { peak: 1000.0, white: 203.0 };
        assert!(screen.is_hdr());
        assert_eq!(screen.film_peak(), 1000.0);
        // Desktop white twice as bright leaves half the room above it.
        assert_eq!(Range { peak: 1000.0, white: 406.0 }.film_peak(), 500.0);
    }
}
