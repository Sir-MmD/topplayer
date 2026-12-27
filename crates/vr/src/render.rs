use crate::{Lens, Output, Settings, Projection, anaglyph};
use glow::HasContext;

const VERTEX: &str = "
out vec2 v_uv;
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";

const FRAGMENT: &str = include_str!("view.frag");

/// One eye of a headset, as OpenXR describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeView {
    /// 0 is the left eye.
    pub eye: usize,
    /// Angles of the view's edges in radians: left, right, down, up. Left and down are negative.
    pub angles: [f32; 4],
    /// Head turn as a quaternion (x, y, z, w).
    pub turn: [f32; 4],
    /// Eye position in metres. Only flat films use it.
    pub position: [f32; 3],
    /// Width, height and distance of the cinema screen for flat films, in metres.
    pub screen: [f32; 3],
}

impl EyeView {
    /// Column-major rotation matrix of the head.
    fn matrix(&self) -> [f32; 9] {
        let [x, y, z, w] = self.turn;
        [
            1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w),
            2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w),
            2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y),
        ]
    }
}

/// Draws a video texture with VR and 3D applied. All calls need the same current GL context.
pub struct Renderer {
    program: glow::Program,
    vao: glow::VertexArray,
}

impl Renderer {
    /// # Safety
    /// A GL 3.3 or GLES 3.0 context must be current.
    pub unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let es = gl.version().is_embedded;
            let header = if es { "#version 300 es\nprecision highp float;\nprecision highp int;\n" } else { "#version 330 core\n" };
            let program = gl.create_program()?;
            for (kind, body) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{header}{body}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            Ok(Self { program, vao: gl.create_vertex_array()? })
        }
    }

    /// Draw `texture` into `viewport` (x, y, width, height; GL origin) of the bound framebuffer.
    /// `texture` holds the frame top row first, which is what mpv writes with flip-y off.
    /// `odd_frame` picks the eye for frame-sequential output.
    ///
    /// # Safety
    /// The context used for [`Renderer::new`] must be current and `texture` must belong to it.
    pub unsafe fn draw(&self, gl: &glow::Context, texture: glow::Texture, viewport: [i32; 4], s: &Settings, odd_frame: bool) {
        unsafe { self.pass(gl, texture, viewport, s, odd_frame, None) }
    }

    /// Draw the view of one headset eye. The output and the view angle in `s` do not matter here.
    ///
    /// # Safety
    /// As for [`Renderer::draw`].
    pub unsafe fn draw_eye(&self, gl: &glow::Context, texture: glow::Texture, viewport: [i32; 4], s: &Settings, eye: &EyeView) {
        unsafe { self.pass(gl, texture, viewport, s, false, Some(eye)) }
    }

    unsafe fn pass(&self, gl: &glow::Context, texture: glow::Texture, viewport: [i32; 4], s: &Settings, odd_frame: bool, headset: Option<&EyeView>) {
        unsafe {
            let at = |name: &str| gl.get_uniform_location(self.program, name);
            let [x, y, w, h] = viewport;
            gl.viewport(x, y, w, h);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));

            gl.uniform_1_i32(at("u_src").as_ref(), 0);
            gl.uniform_1_i32(at("u_projection").as_ref(), s.projection.code());
            gl.uniform_1_i32(at("u_layout").as_ref(), s.layout as i32);
            let output = match s.output {
                Output::FrameSequential if odd_frame => Output::RightOnly,
                Output::FrameSequential => Output::LeftOnly,
                other => other,
            };
            gl.uniform_1_i32(at("u_output").as_ref(), if headset.is_some() { 9 } else { output.code() });
            if let Some(e) = headset {
                gl.uniform_1_i32(at("u_eye").as_ref(), e.eye as i32);
                let [left, right, down, up] = e.angles.map(f32::tan);
                gl.uniform_4_f32(at("u_edges").as_ref(), left, right, down, up);
                gl.uniform_matrix_3_f32_slice(at("u_head").as_ref(), false, &e.matrix());
                gl.uniform_3_f32(at("u_from").as_ref(), e.position[0], e.position[1], e.position[2]);
                gl.uniform_3_f32(at("u_screen").as_ref(), e.screen[0], e.screen[1], e.screen[2]);
            }
            gl.uniform_1_i32(at("u_lens").as_ref(), match s.lens { Lens::Normal => 0, Lens::LittlePlanet => 1, Lens::FourCameras => 2 });
            gl.uniform_1_i32(at("u_swap").as_ref(), s.swap_eyes.into());
            gl.uniform_1_i32(at("u_mirror").as_ref(), s.mirror.into());
            gl.uniform_1_i32(at("u_wrap180").as_ref(), s.wrap_180.into());
            gl.uniform_2_f32(at("u_origin").as_ref(), x as f32, y as f32);
            gl.uniform_2_f32(at("u_size").as_ref(), w as f32, h as f32);
            gl.uniform_2_f32(at("u_shift").as_ref(), s.right_shift[0], s.right_shift[1]);
            gl.uniform_1_f32(at("u_fov").as_ref(), s.camera.fov.to_radians());
            let lens = if let Projection::Fisheye { lens } = s.projection { lens } else { 180.0 };
            gl.uniform_1_f32(at("u_lens_angle").as_ref(), lens.to_radians());
            gl.uniform_matrix_3_f32_slice(at("u_view").as_ref(), false, &s.camera.matrix());
            if let Output::Anaglyph(colors, style) = output {
                let (left, right) = anaglyph::matrices(colors, style);
                // Row-major data needs a transpose, which GLES 3 allows.
                gl.uniform_matrix_3_f32_slice(at("u_mix_left").as_ref(), true, left.as_flattened());
                gl.uniform_matrix_3_f32_slice(at("u_mix_right").as_ref(), true, right.as_flattened());
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// Cover the whole viewport, for passes where only blending matters.
    ///
    /// # Safety
    /// The context used for [`Renderer::new`] must be current.
    pub unsafe fn fill(&self, gl: &glow::Context) {
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// # Safety
    /// The context used for [`Renderer::new`] must be current.
    pub unsafe fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
    }
}
