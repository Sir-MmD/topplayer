//! Seek bar thumbnails, decoded by a second quiet player on its own thread.

use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use topplayer_core::{Event, Player, SoftVideo};
use topplayer_vr::{Layout, Projection};

pub type Picture = SharedPixelBuffer<Rgba8Pixel>;

pub enum Ask {
    Open(String),
    At(f64),
}

/// `done` gets the time that was asked for and its picture, on the worker thread.
pub fn start(done: impl Fn(f64, Picture) + Send + 'static) -> Sender<Ask> {
    let (send, receive) = channel();
    std::thread::Builder::new().name("thumbnails".into()).spawn(move || work(&receive, done)).expect("thread");
    send
}

fn work(asks: &Receiver<Ask>, done: impl Fn(f64, Picture)) {
    let mut open: Option<(Player, SoftVideo)> = None;
    let mut path = String::new();
    let mut cache: HashMap<u64, Picture> = HashMap::new();
    // An ask that arrived while an older one was still being decoded.
    let mut next: Option<Ask> = None;
    while let Some(first) = next.take().or_else(|| asks.recv().ok()) {
        // Only the newest position matters while the mouse is moving.
        let mut want = None;
        for ask in std::iter::once(first).chain(asks.try_iter()) {
            match ask {
                Ask::Open(p) => {
                    (path, open, want) = (p, None, None);
                    cache.clear();
                }
                Ask::At(t) => want = Some(t),
            }
        }
        let Some(t) = want else { continue };
        let key = (t * 25.0) as u64;
        if let Some(picture) = cache.get(&key) {
            done(t, picture.clone());
            continue;
        }
        if open.is_none() {
            open = load(&path);
        }
        let Some((player, video)) = &open else { continue };
        let shape = player.number("video-params/aspect").unwrap_or(1.78).clamp(0.3, 4.0);
        let (w, h) = if shape > 1.0 { (480, (480.0 / shape) as usize & !1) } else { ((480.0 * shape) as usize & !1, 480) };
        // The very frame a click would go to, not the nearest one that is quick to reach.
        player.events();
        if player.command(&["seek", &t.to_string(), "absolute+exact"]).is_err() {
            continue;
        }
        let start = Instant::now();
        let mut pixels = None;
        let ready = loop {
            let done = player.events().contains(&Event::Restarted);
            if video.waiting() {
                pixels = video.render(w, h).ok();
            }
            if done {
                break true;
            }
            // In films that decode slowly, give up on an old position for a newer one, but still show some on the way.
            if start.elapsed() > PATIENCE && next.is_none() {
                next = asks.try_recv().ok();
            }
            if next.is_some() || start.elapsed() > Duration::from_secs(8) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        if !ready {
            continue;
        }
        if let Some(pixels) = pixels.or_else(|| video.render(w, h).ok()) {
            let picture = Picture::clone_from_slice(&pixels, w as u32, h as u32);
            if cache.len() > 400 {
                cache.clear();
            }
            cache.insert(key, picture.clone());
            done(t, picture);
        }
    }
}

const PATIENCE: Duration = Duration::from_millis(250);

fn wait(player: &Player, event: &Event) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        if player.events().contains(event) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    false
}

fn load(path: &str) -> Option<(Player, SoftVideo)> {
    // Half the processor is enough to be quicker than a graphics chip here, and leaves the film alone.
    let threads = (std::thread::available_parallelism().map_or(4, usize::from) / 2).clamp(2, 12).to_string();
    let player = Player::new(&[
        ("vo", "libmpv"), ("config", "no"), ("ao", "null"), ("aid", "no"), ("sid", "no"), ("pause", "yes"), ("keep-open", "yes"), ("hwdec", "no"),
        ("vd-lavc-skiploopfilter", "all"), ("vd-lavc-fast", "yes"), ("vd-lavc-threads", &threads), ("demuxer-max-bytes", "8MiB"), ("demuxer-readahead-secs", "0"),
        ("sws-scaler", "fast-bilinear"), ("osd-level", "0"), ("load-scripts", "no"), ("ytdl", "no"), ("keepaspect", "no"),
    ])
    .ok()?;
    let video = SoftVideo::new(&player).ok()?;
    player.command(&["loadfile", path]).ok()?;
    wait(&player, &Event::Restarted).then_some((player, video))
}

/// The part of a frame worth showing: one eye, and only what is ahead for full 360 pictures.
pub fn crop(picture: &Picture, layout: Layout, projection: Projection) -> Picture {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let (mut x, mut y, mut cw, mut ch) = (0, 0, w, h);
    match layout {
        Layout::Mono => {}
        Layout::SideBySide => cw /= 2,
        Layout::TopBottom => ch /= 2,
    }
    if projection == Projection::Equirect360 {
        (x, y, cw, ch) = (cw * 3 / 10, ch / 4, cw * 4 / 10, ch / 2);
    }
    if (cw, ch) == (w, h) {
        return picture.clone();
    }
    let source = picture.as_bytes();
    let rows: Vec<u8> = (y..y + ch).flat_map(|row| source[(row * w + x) * 4..][..cw * 4].iter().copied()).collect();
    Picture::clone_from_slice(&rows, cw as u32, ch as u32)
}

/// Save a grid of evenly spaced frames as one PNG.
pub fn contact_sheet(path: &str, out: &std::path::Path, columns: u32, rows: u32) -> Result<(), String> {
    const GAP: u32 = 8;
    let (player, video) = load(path).ok_or("this file has no picture to show")?;
    let length = player.number("duration").filter(|d| *d > 0.0).ok_or("the length is unknown")?;
    let shape = player.number("video-params/aspect").unwrap_or(1.78).clamp(0.3, 4.0);
    let (w, h) = (400u32, (400.0 / shape) as u32 & !1);
    let mut sheet = image::RgbaImage::from_pixel(columns * (w + GAP) + GAP, rows * (h + GAP) + GAP, image::Rgba([33, 31, 31, 255]));
    let total = columns * rows;
    for i in 0..total {
        let at = length * (f64::from(i) + 0.5) / f64::from(total);
        player.events();
        player.command(&["seek", &at.to_string(), "absolute+exact"]).map_err(|e| e.to_string())?;
        if !wait(&player, &Event::Restarted) {
            continue;
        }
        let pixels = video.render(w as usize, h as usize).map_err(|e| e.to_string())?;
        let cell = image::RgbaImage::from_raw(w, h, pixels).ok_or("bad frame")?;
        image::imageops::replace(&mut sheet, &cell, i64::from(GAP + i % columns * (w + GAP)), i64::from(GAP + i / columns * (h + GAP)));
    }
    sheet.save(out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(whole, ignore = "the test program has no ffmpeg inside")]
    fn shows_the_exact_frame() {
        // One keyframe in eight seconds, and every frame a little brighter than the one before.
        let file = std::env::temp_dir().join(format!("topplayer-thumb-{}.mkv", std::process::id()));
        crate::online::ffmpeg(&["-f", "lavfi", "-i", "color=black:s=160x90:r=25:d=8,format=gray,geq=lum=N+20,format=yuv420p", "-c:v", "libx264", "-qp", "4", "-g", "999", &file.to_string_lossy()]).unwrap();
        let (send, receive) = channel();
        let ask = start(move |t, picture| { send.send((t, f32::from(picture.as_bytes()[0]))).ok(); });
        ask.send(Ask::Open(file.to_string_lossy().into())).unwrap();
        let brightness = |t: f64| {
            ask.send(Ask::At(t)).unwrap();
            let (at, value) = receive.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(at, t);
            value
        };
        for t in [6.02, 0.5, 7.5, 3.3, 3.34, 1.0] {
            let frame = brightness(t) - 20.0;
            assert!((f64::from(frame) - t * 25.0).abs() < 1.6, "at {t} the picture is frame {frame}");
        }
        std::fs::remove_file(file).ok();
    }

    /// How long pictures take: TOPPLAYER_CLIP=FILE cargo test --release speed -- --ignored --nocapture
    #[test]
    #[ignore = "needs a film"]
    fn speed() {
        let (send, receive) = channel();
        let ask = start(move |_, _| { send.send(()).ok(); });
        ask.send(Ask::Open(std::env::var("TOPPLAYER_CLIP").unwrap())).unwrap();
        for t in [1.0, 11.0, 19.5, 25.0, 38.0, 49.9, 30.1] {
            let start = Instant::now();
            ask.send(Ask::At(t)).unwrap();
            receive.recv_timeout(Duration::from_secs(20)).unwrap();
            println!("{t} s: {} ms", start.elapsed().as_millis());
        }
    }
}
