//! Compares the GPU output with ffmpeg's `v360` and `stereo3d` filters.
//! Needs ffmpeg and a GPU with EGL; run with `cargo test -p topplayer-vr -- --nocapture` for scores.

use glow::HasContext;
use khronos_egl as egl;
use std::io::Write;
use std::process::{Command, Stdio};
use topplayer_vr::*;

const VIEW: (usize, usize) = (640, 360);
const EYE: (usize, usize) = (2048, 1024);

struct Image {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

struct Gpu {
    gl: glow::Context,
    renderer: Renderer,
    _egl: egl::DynamicInstance<egl::EGL1_4>,
}

impl Gpu {
    fn new() -> Self {
        unsafe {
            let lib = egl::DynamicInstance::<egl::EGL1_4>::load_required().expect("libEGL");
            let display = lib.get_display(egl::DEFAULT_DISPLAY).expect("EGL display");
            lib.initialize(display).unwrap();
            lib.bind_api(egl::OPENGL_ES_API).unwrap();
            let config = lib
                .choose_first_config(display, &[egl::SURFACE_TYPE, egl::PBUFFER_BIT, egl::RENDERABLE_TYPE, egl::OPENGL_ES2_BIT, egl::NONE])
                .unwrap()
                .expect("EGL config");
            let context = lib.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE]).unwrap();
            let surface = lib.create_pbuffer_surface(display, config, &[egl::WIDTH, 16, egl::HEIGHT, 16, egl::NONE]).unwrap();
            lib.make_current(display, Some(surface), Some(surface), Some(context)).unwrap();
            let gl = glow::Context::from_loader_function(|s| lib.get_proc_address(s).map_or(std::ptr::null(), |p| p as *const _));
            println!("GPU: {}", gl.get_parameter_string(glow::RENDERER));
            let renderer = Renderer::new(&gl).expect("shader");
            Self { gl, renderer, _egl: lib }
        }
    }

    fn texture(&self, w: usize, h: usize, data: Option<&[u8]>) -> glow::Texture {
        unsafe {
            let gl = &self.gl;
            let t = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let (inner, format) = if data.is_some() { (glow::RGB8, glow::RGB) } else { (glow::RGBA8, glow::RGBA) };
            gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, w as i32, h as i32, 0, format, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(data));
            for (key, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
            }
            t
        }
    }

    fn draw(&self, src: &Image, size: (usize, usize), s: &Settings) -> Image {
        self.draw_as(src, size, s, None)
    }

    fn draw_as(&self, src: &Image, (w, h): (usize, usize), s: &Settings, eye: Option<&EyeView>) -> Image {
        unsafe {
            let gl = &self.gl;
            let input = self.texture(src.w, src.h, Some(&src.rgb));
            let target = self.texture(w, h, None);
            let fbo = gl.create_framebuffer().unwrap();
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target), 0);
            match eye {
                Some(e) => self.renderer.draw_eye(gl, input, [0, 0, w as i32, h as i32], s, e),
                None => self.renderer.draw(gl, input, [0, 0, w as i32, h as i32], s, false),
            }
            let mut rgba = vec![0; w * h * 4];
            gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
            assert_eq!(gl.get_error(), glow::NO_ERROR);
            gl.delete_framebuffer(fbo);
            gl.delete_texture(input);
            gl.delete_texture(target);
            // GL reads the bottom row first.
            let rgb = rgba.chunks(w * 4).rev().flat_map(|row| row.chunks(4).flat_map(|p| [p[0], p[1], p[2]])).collect();
            Image { w, h, rgb }
        }
    }
}

fn ffmpeg(src: &Image, filter: &str, w: usize, h: usize) -> Image {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", src.w, src.h), "-i", "-"])
        .args(["-vf", &format!("format=gbrp,{filter},format=rgb24"), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut stdin = child.stdin.take().unwrap();
    let data = src.rgb.clone();
    let feed = std::thread::spawn(move || stdin.write_all(&data));
    let out = child.wait_with_output().unwrap();
    feed.join().unwrap().ok();
    assert_eq!(out.stdout.len(), w * h * 3, "ffmpeg output size for {filter}");
    Image { w, h, rgb: out.stdout }
}

/// A smooth 360 degree scene with no symmetry, so any wrong turn or flip shows.
fn scene(phase: f32) -> Image {
    let (w, h) = EYE;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let lon = ((x as f32 + 0.5) / w as f32 - 0.5) * std::f32::consts::TAU;
            let lat = (0.5 - (y as f32 + 0.5) / h as f32) * std::f32::consts::PI;
            let d = [lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos()];
            let wave = |a: f32, b: f32, c: f32, p: f32| ((a * d[0] + b * d[1] + c * d[2] + p + phase).sin() * 0.45 + 0.5) * 255.0;
            rgb.extend([wave(3.0, 1.0, 2.0, 0.3) as u8, wave(-1.0, 4.0, 1.5, 1.1) as u8, wave(2.0, -1.0, -5.0, 2.0) as u8]);
        }
    }
    Image { w, h, rgb }
}

fn join(a: &Image, b: &Image, side: bool) -> Image {
    if !side {
        return Image { w: a.w, h: a.h * 2, rgb: [a.rgb.as_slice(), &b.rgb].concat() };
    }
    let rgb = a.rgb.chunks(a.w * 3).zip(b.rgb.chunks(b.w * 3)).flat_map(|(l, r)| [l, r].concat()).collect();
    Image { w: a.w * 2, h: a.h, rgb }
}

fn psnr(a: &Image, b: &Image) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let mse = a.rgb.iter().zip(&b.rgb).map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2)).sum::<f64>() / a.rgb.len() as f64;
    if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64.powi(2) / mse).log10() }
}

fn flat_view(src: &Image, c: Camera) -> Image {
    let (w, h) = VIEW;
    let v_fov = 2.0 * ((c.fov.to_radians() / 2.0).tan() * h as f32 / w as f32).atan().to_degrees();
    let f = format!("v360=e:flat:h_fov={}:v_fov={v_fov}:yaw={}:pitch={}:roll={}:w={w}:h={h}", c.fov, c.yaw, c.pitch, c.roll);
    ffmpeg(src, &f, w, h)
}

#[test]
fn matches_ffmpeg() {
    let gpu = Gpu::new();
    let mut bad = Vec::new();
    let mut check = |name: String, score: f64, least: f64| {
        println!("{score:6.1} dB  {name}");
        if score < least {
            bad.push(format!("{name}: {score:.1} dB"));
        }
    };
    let (left, right) = (scene(0.0), scene(0.9));

    let cameras = [(0.0, 0.0, 0.0, 90.0), (70.0, 0.0, 0.0, 90.0), (0.0, 50.0, 0.0, 90.0), (0.0, -65.0, 0.0, 80.0), (180.0, 0.0, 0.0, 100.0), (-120.0, 35.0, 0.0, 70.0), (30.0, 20.0, 25.0, 90.0)]
        .map(|(yaw, pitch, roll, fov)| Camera { yaw, pitch, roll, fov });
    let sources = [
        ("equirect 360", Projection::Equirect360, None, true),
        ("cubemap", Projection::Cubemap, Some(("v360=e:c3x2:w=1536:h=1024", 1536, 1024)), true),
        ("EAC", Projection::Eac, Some(("v360=e:eac:w=1536:h=1024", 1536, 1024)), true),
        ("equirect 180", Projection::Equirect180, Some(("v360=e:hequirect:w=1024:h=1024", 1024, 1024)), false),
        ("fisheye 180", Projection::Fisheye { lens: 180.0 }, Some(("v360=e:fisheye:h_fov=180:v_fov=180:w=1536:h=1536", 1536, 1536)), false),
    ];
    for (name, projection, convert, full) in sources {
        let src = match convert {
            Some((f, w, h)) => ffmpeg(&left, f, w, h),
            None => scene(0.0),
        };
        // Half-sphere sources only hold what is in front.
        for camera in cameras.iter().filter(|c| full || (c.yaw == 0.0 && c.pitch == 0.0)) {
            let ours = gpu.draw(&src, VIEW, &Settings { projection, camera: *camera, ..Default::default() });
            check(format!("{name} yaw {} pitch {} roll {}", camera.yaw, camera.pitch, camera.roll), psnr(&ours, &flat_view(&left, *camera)), 34.0);
        }
    }

    // Stereo VR: each eye must come from its own half.
    for (layout, side) in [(Layout::SideBySide, true), (Layout::TopBottom, false)] {
        let src = join(&left, &right, side);
        for (output, swap_eyes, eye) in [(Output::LeftOnly, false, &left), (Output::RightOnly, false, &right), (Output::LeftOnly, true, &right)] {
            let ours = gpu.draw(&src, VIEW, &Settings { projection: Projection::Equirect360, layout, output, swap_eyes, ..Default::default() });
            check(format!("stereo VR {layout:?} {output:?} swap {swap_eyes}"), psnr(&ours, &flat_view(eye, Camera::default())), 34.0);
        }
    }

    // A headset eye that looks where the camera looks must see the same picture.
    let pair = join(&left, &right, true);
    let level = VIEW.1 as f32 / VIEW.0 as f32;
    for (yaw, pitch) in [(0.0f32, 0.0f32), (70.0, 0.0), (0.0, 50.0), (-120.0, 35.0)] {
        for (number, scene) in [(0, &left), (1, &right)] {
            // Turn around the vertical axis first, then tilt. Positive OpenXR turns go left.
            let ((ys, yc), (ps, pc)) = ((-yaw.to_radians() / 2.0).sin_cos(), (pitch.to_radians() / 2.0).sin_cos());
            let half_height = level.atan();
            let quarter = std::f32::consts::FRAC_PI_4;
            let eye = EyeView { eye: number, angles: [-quarter, quarter, -half_height, half_height], turn: [yc * ps, ys * pc, -ys * ps, yc * pc], position: [0.03, 1.0, 0.2], screen: [1.0, 1.0, 1.0] };
            let ours = gpu.draw_as(&pair, VIEW, &Settings { projection: Projection::Equirect360, layout: Layout::SideBySide, ..Default::default() }, Some(&eye));
            check(format!("headset eye {number} yaw {yaw} pitch {pitch}"), psnr(&ours, &flat_view(scene, Camera { yaw, pitch, ..Default::default() })), 34.0);
        }
    }
    // The cinema screen: 2 m wide and 1 m away fills a 90 degree view from the middle.
    // From 10 cm further right the view must shift by 5 percent of the width.
    let small = |x: f32| {
        let (q, v) = (std::f32::consts::FRAC_PI_4, 0.5f32.atan());
        let eye = EyeView { eye: 1, angles: [-q, q, -v, v], turn: [0.0, 0.0, 0.0, 1.0], position: [x, 0.0, 0.0], screen: [2.0, 1.0, 1.0] };
        gpu.draw_as(&pair, EYE, &Settings { layout: Layout::SideBySide, ..Default::default() }, Some(&eye))
    };
    check("headset cinema screen".into(), psnr(&small(0.0), &right), 45.0);
    let moved = small(0.1);
    let shift = EYE.0 / 20;
    let expected = Image { w: EYE.0, h: EYE.1, rgb: right.rgb.chunks(EYE.0 * 3).flat_map(|row| [&row[shift * 3..], &vec![0; shift * 3]].concat()).collect() };
    check("headset cinema screen from the side".into(), psnr(&moved, &expected), 38.0);

    // Flat 3D output modes.
    let (w, h) = EYE;
    use AnaglyphColors::*;
    use AnaglyphStyle::*;
    let modes = [
        (Output::LeftOnly, "ml", w, h), (Output::RightOnly, "mr", w, h), (Output::SideBySide, "sbsl", 2 * w, h), (Output::TopBottom, "abl", w, 2 * h),
        (Output::Anaglyph(RedCyan, Gray), "arcg", w, h), (Output::Anaglyph(RedCyan, HalfColor), "arch", w, h), (Output::Anaglyph(RedCyan, Color), "arcc", w, h), (Output::Anaglyph(RedCyan, Dubois), "arcd", w, h),
        (Output::Anaglyph(GreenMagenta, Gray), "agmg", w, h), (Output::Anaglyph(GreenMagenta, HalfColor), "agmh", w, h), (Output::Anaglyph(GreenMagenta, Color), "agmc", w, h), (Output::Anaglyph(GreenMagenta, Dubois), "agmd", w, h),
        (Output::Anaglyph(YellowBlue, Gray), "aybg", w, h), (Output::Anaglyph(YellowBlue, HalfColor), "aybh", w, h), (Output::Anaglyph(YellowBlue, Color), "aybc", w, h), (Output::Anaglyph(YellowBlue, Dubois), "aybd", w, h),
        (Output::Anaglyph(RedBlue, Gray), "arbg", w, h), (Output::Anaglyph(RedGreen, Gray), "argg", w, h),
    ];
    for (output, code, w, h) in modes {
        let ours = gpu.draw(&pair, (w, h), &Settings { layout: Layout::SideBySide, output, ..Default::default() });
        // ffmpeg gives the left eye blue in these three but yellow in its Dubois mode.
        // We always give the left eye yellow, so feed ffmpeg the eyes the other way round.
        let input = if ["aybg", "aybh", "aybc"].contains(&code) { "sbsr" } else { "sbsl" };
        check(format!("3D output {code}"), psnr(&ours, &ffmpeg(&pair, &format!("stereo3d={input}:{code}"), w, h)), 38.0);
    }

    // Interleaved modes: check the pattern pixel by pixel, with row 0 showing the left eye.
    let sample = |img: &Image, x: usize, y: usize| -> [u8; 3] { img.rgb[(y * img.w + x) * 3..][..3].try_into().unwrap() };
    for (output, right_eye) in [
        (Output::RowInterleaved, (|_, y| y % 2 == 1) as fn(usize, usize) -> bool),
        (Output::ColumnInterleaved, |x, _| x % 2 == 1),
        (Output::Checkerboard, |x, y| (x + y) % 2 == 1),
    ] {
        let ours = gpu.draw(&pair, EYE, &Settings { layout: Layout::SideBySide, output, ..Default::default() });
        let wrong = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| {
            let want = sample(if right_eye(x, y) { &right } else { &left }, x, y);
            sample(&ours, x, y).iter().zip(want).any(|(a, b)| a.abs_diff(b) > 2)
        });
        let wrong = wrong.count();
        check(format!("{output:?}: {wrong} wrong pixels"), if wrong == 0 { 99.0 } else { 0.0 }, 90.0);
    }
    assert!(bad.is_empty(), "too far from the reference:\n{}", bad.join("\n"));
}
