//! Frames as brightness plus color at half size, 1.5 instead of 4 bytes for each pixel. Video is
//! stored like that anyway, so nothing visible is lost.

use glow::HasContext;

const VERTEX: &str = "#version 330 core
void main() { gl_Position = vec4(vec2((gl_VertexID << 1) & 2, gl_VertexID & 2) * 2.0 - 1.0, 0.0, 1.0); }";

// Rows from 0 to the height hold the brightness. Below, blue is on the left and red on the right.
const PACK: &str = "#version 330 core
uniform sampler2D u_src;
out float value;
void main() {
    ivec2 size = textureSize(u_src, 0), p = ivec2(gl_FragCoord.xy), small = (size + 1) / 2;
    const vec3 weights = vec3(0.2126, 0.7152, 0.0722);
    if (p.y < size.y) { value = dot(texelFetch(u_src, min(p, size - 1), 0).rgb, weights); return; }
    p.y -= size.y;
    bool red = p.x >= small.x;
    if (red) p.x -= small.x;
    // The point between four pixels averages them.
    vec3 c = textureLod(u_src, vec2(p * 2 + 1) / vec2(size), 0.0).rgb;
    float y = dot(c, weights);
    value = (red ? (c.r - y) / 1.5748 : (c.b - y) / 1.8556) + 128.0 / 255.0;
}";

const UNPACK: &str = "#version 330 core
uniform sampler2D u_src;
uniform ivec2 u_full;
out vec4 color;
void main() {
    ivec2 p = ivec2(gl_FragCoord.xy), small = (u_full + 1) / 2;
    float y = texelFetch(u_src, p, 0).r;
    vec2 at = clamp(gl_FragCoord.xy * 0.5, vec2(0.5), vec2(small) - 0.5) + vec2(0.0, u_full.y);
    vec2 all = vec2(textureSize(u_src, 0));
    float b = textureLod(u_src, at / all, 0.0).r - 128.0 / 255.0;
    float r = textureLod(u_src, (at + vec2(small.x, 0.0)) / all, 0.0).r - 128.0 / 255.0;
    vec3 c = vec3(y + 1.5748 * r, y - 0.187324 * b - 0.468124 * r, y + 1.8556 * b);
    color = vec4(clamp(c, 0.0, 1.0), 1.0);
}";

/// Size of the packed picture.
pub fn packed((w, h): (i32, i32)) -> (i32, i32) {
    ((w + 1) / 2 * 2, h + (h + 1) / 2)
}

/// One direction of the conversion, with what it needs in one GL context.
pub struct Converter {
    program: glow::Program,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
}

impl Converter {
    pub fn new(gl: &glow::Context, pack: bool) -> Result<Self, String> {
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, if pack { PACK } else { UNPACK })] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, source);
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
            Ok(Self { program, vao: gl.create_vertex_array()?, fbo: gl.create_framebuffer()? })
        }
    }

    /// Convert `from` into `to`, whose size is `area`. `full` is the size of the plain picture.
    /// The framebuffer with the result stays bound.
    pub fn run(&self, gl: &glow::Context, from: glow::Texture, to: glow::Texture, area: (i32, i32), full: (i32, i32)) {
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(to), 0);
            gl.viewport(0, 0, area.0, area.1);
            for off in [glow::BLEND, glow::DEPTH_TEST, glow::CULL_FACE, glow::SCISSOR_TEST, glow::FRAMEBUFFER_SRGB] {
                gl.disable(off);
            }
            gl.use_program(Some(self.program));
            gl.uniform_1_i32(gl.get_uniform_location(self.program, "u_src").as_ref(), 0);
            gl.uniform_2_i32(gl.get_uniform_location(self.program, "u_full").as_ref(), full.0, full.1);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(from));
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    pub fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_framebuffer(self.fbo);
        }
    }
}

/// Give a texture memory. `data` fills it.
pub fn allocate(gl: &glow::Context, texture: glow::Texture, (w, h): (i32, i32), one_channel: bool, data: Option<&[u8]>) {
    unsafe {
        let (inner, outer) = if one_channel { (glow::R8, glow::RED) } else { (glow::RGBA8, glow::RGBA) };
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, w, h, 0, outer, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(data));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        for (key, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
        }
    }
}

/// Smaller copies of a texture, so it does not shimmer when shown at a distance.
pub fn shrink(gl: &glow::Context, texture: glow::Texture) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
        gl.bind_texture(glow::TEXTURE_2D, None);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// There and back must give the same picture, also for odd sizes.
    #[test]
    fn frames_survive_packing() {
        let egl = unsafe { crate::graphics::Egl::load_required() }.unwrap();
        let share = crate::Share::everywhere(&std::sync::Arc::new(egl)).pop().expect("a graphics chip");
        let gl = share.enter().unwrap();
        for (w, h) in [(640usize, 360usize), (641, 361)] {
            let wave = |x: usize, y: usize, a: f32, b: f32| ((x as f32 * a + y as f32 * b).sin() * 100.0 + 128.0) as u8;
            let input: Vec<u8> = (0..w * h).flat_map(|i| [wave(i % w, i / w, 0.02, 0.01), wave(i % w, i / w, -0.015, 0.03), wave(i % w, i / w, 0.01, -0.02), 255]).collect();
            let full = (w as i32, h as i32);
            let output = unsafe {
                let t = [(); 3].map(|()| gl.create_texture().unwrap());
                allocate(&gl, t[0], full, false, Some(&input));
                allocate(&gl, t[1], packed(full), true, None);
                allocate(&gl, t[2], full, false, None);
                Converter::new(&gl, true).unwrap().run(&gl, t[0], t[1], packed(full), full);
                Converter::new(&gl, false).unwrap().run(&gl, t[1], t[2], full, full);
                let mut out = vec![0; w * h * 4];
                gl.read_pixels(0, 0, full.0, full.1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut out)));
                assert_eq!(gl.get_error(), glow::NO_ERROR);
                out
            };
            let worst = input.iter().zip(&output).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            let mean = input.iter().zip(&output).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / input.len() as f64;
            assert!(worst <= 6 && mean < 0.7, "{w}x{h}: off by {mean:.2}, at worst {worst}");
        }
        share.leave();
    }
}
