//! Files that store the second eye as an extra layer: spatial video (MV-HEVC) and 3D Blu-ray (MVC).
//!
//! mpv only plays the first eye of these. Here both eyes are decoded and joined side by side into one
//! uncompressed stream, which mpv plays like any other file and can seek in, because every frame has
//! the same size.

use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Result, Seek, SeekFrom};
use std::process::{Child, ChildStdout, Stdio};
use std::time::Duration;
use topplayer_core::Source;
use topplayer_mvc::{Decoder, Picture, Splitter, second_view_sets};

pub const SCHEME: &str = "eyes";

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Stream parts for the left and the right eye.
    Spatial(String, String),
    /// Parameter sets for the second eye that are stored outside the stream.
    BluRay(Vec<Vec<u8>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub file: String,
    kind: Kind,
    /// Size of one eye.
    width: usize,
    height: usize,
    /// Frames per second as a fraction.
    rate: (u64, u64),
    frames: u64,
    start: f64,
    /// More than 8 bits per color.
    deep: bool,
    /// The mpv filter that brings back HDR colors, which the stream cannot describe.
    pub colors: &'static str,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

/// ffprobe writes binary data as a hex dump with addresses and text around it.
fn from_dump(dump: &str) -> Vec<u8> {
    dump.lines()
        .filter_map(|l| l.split_once(": "))
        .flat_map(|(_, l)| l.split("  ").next().unwrap_or("").split(' ').flat_map(|w| (0..w.len() / 2).filter_map(|i| u8::from_str_radix(&w[i * 2..i * 2 + 2], 16).ok()).collect::<Vec<_>>()).collect::<Vec<_>>())
        .collect()
}

/// Does the stream hold slices for a second view? They are often not announced anywhere.
fn has_second_view(file: &str) -> bool {
    let out = crate::tools::command("ffmpeg").args(["-v", "quiet", "-nostdin", "-i", file, "-map", "0:v:0", "-c", "copy", "-frames:v", "3", "-bsf:v", "h264_mp4toannexb", "-f", "h264", "-"]).stderr(Stdio::null()).output();
    let (mut found, mut units) = (false, Splitter::default());
    if let Ok(out) = out {
        units.push(&out.stdout, |n| found |= n[0] & 31 == 20);
        units.finish(|n| found |= n[0] & 31 == 20);
    }
    found
}

/// Look for a second eye in what ffprobe says about a file.
pub fn find(file: &str, probe: &Value) -> Option<Film> {
    let s = &probe["streams"][0];
    let text = |key: &str| s[key].as_str().unwrap_or_default();
    let kind = match text("codec_name") {
        "hevc" => {
            let ids: Vec<&str> = text("view_ids_available").split(',').filter(|i| !i.is_empty()).collect();
            if ids.len() < 2 {
                return None;
            }
            if text("view_pos_available").contains("left") && text("view_pos_available").contains("right") {
                Kind::Spatial("vpos:left".into(), "vpos:right".into())
            } else {
                // Without positions the main view, number 0, is the left eye by custom.
                let other = ids.iter().find(|i| **i != "0")?;
                Kind::Spatial("view:0".into(), format!("view:{other}"))
            }
        }
        "h264" => {
            let sets = second_view_sets(&from_dump(text("extradata")));
            if sets.is_empty() && !has_second_view(file) {
                return None;
            }
            Kind::BluRay(sets)
        }
        _ => return None,
    };
    let (n, d) = text("avg_frame_rate").split_once('/')?;
    let rate = (n.parse().ok().filter(|n| *n > 0)?, d.parse().ok().filter(|d| *d > 0)?);
    let seconds = number(&s["duration"]).or_else(|| number(&probe["format"]["duration"]))?;
    let colors = match text("color_transfer") {
        "smpte2084" => "format=colormatrix=bt.2020-ncl:primaries=bt.2020:gamma=pq",
        "arib-std-b67" => "format=colormatrix=bt.2020-ncl:primaries=bt.2020:gamma=hlg",
        _ => "",
    };
    Some(Film {
        file: file.into(),
        kind,
        width: s["width"].as_u64()? as usize & !1,
        height: s["height"].as_u64()? as usize & !1,
        rate,
        frames: ((seconds * rate.0 as f64 / rate.1 as f64).round() as u64).max(1),
        start: number(&s["start_time"]).unwrap_or(0.0),
        deep: text("pix_fmt").contains("10") || text("pix_fmt").contains("12"),
        colors,
    })
}

impl Film {
    pub fn address(&self) -> String {
        format!("{SCHEME}://{}", self.file)
    }

    pub fn format(&self) -> &'static str {
        match self.kind {
            Kind::Spatial(..) => "MV-HEVC",
            Kind::BluRay(_) => "MVC",
        }
    }

    pub fn eye(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn header(&self) -> Vec<u8> {
        format!("YUV4MPEG2 W{} H{} F{}:{} Ip A1:1 {}\n", self.width * 2, self.height, self.rate.0, self.rate.1, if self.deep { "C420p10 XYSCSS=420P10" } else { "C420mpeg2 XYSCSS=420MPEG2" }).into_bytes()
    }

    fn frame_size(&self) -> usize {
        self.width * 2 * self.height * 3 / 2 * if self.deep { 2 } else { 1 }
    }

    fn seconds(&self, frame: u64) -> f64 {
        frame as f64 * self.rate.1 as f64 / self.rate.0 as f64
    }
}

/// Decoding that runs forward from one frame.
struct Feed {
    child: Child,
    out: ChildStdout,
    /// The frame that comes next.
    next: u64,
    bluray: Option<BluRay>,
}

struct BluRay {
    decoder: Decoder,
    units: Splitter,
    ready: VecDeque<Picture>,
    /// Frames before the first full picture cannot be decoded and are left out.
    started: bool,
    ended: bool,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Feed {
    fn new(film: &Film, frame: u64) -> Result<Self> {
        let failed = || std::io::Error::other("the second eye could not be decoded");
        // Half a frame early, so rounding never skips the wanted one.
        let at = film.start + (film.seconds(frame) - film.seconds(1) / 2.0).max(0.0);
        let mut c = crate::tools::command("ffmpeg");
        c.args(["-v", "error", "-nostdin", "-ss", &format!("{at:.6}")]).stdin(Stdio::null()).stdout(Stdio::piped());
        match &film.kind {
            Kind::Spatial(left, right) => {
                let filter = format!("[0:v:0:{left}][0:v:0:{right}]hstack,fps={}/{},format={}", film.rate.0, film.rate.1, if film.deep { "yuv420p10le" } else { "yuv420p" });
                c.args(["-i", &film.file, "-filter_complex", &filter, "-f", "rawvideo", "-"]).stderr(Stdio::null());
                let mut child = c.spawn()?;
                let out = child.stdout.take().ok_or_else(failed)?;
                Ok(Self { child, out, next: frame, bluray: None })
            }
            Kind::BluRay(sets) => {
                // Copying starts at the full picture before the wanted time. The second output says when that is.
                c.args(["-copyts", "-i", &film.file, "-map", "0:v:0", "-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "h264", "pipe:1"]);
                c.args(["-map", "0:v:0", "-c", "copy", "-frames:v", "1", "-flush_packets", "1", "-f", "framecrc", "pipe:2"]).stderr(Stdio::piped());
                let mut child = c.spawn()?;
                let (out, log) = (child.stdout.take().ok_or_else(failed)?, child.stderr.take().ok_or_else(failed)?);
                let (tell, told) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let mut base = (1.0, 1.0);
                    for line in BufReader::new(log).lines().map_while(Result::ok) {
                        if let Some((n, d)) = line.strip_prefix("#tb 0: ").and_then(|t| t.split_once('/')) {
                            base = (n.parse().unwrap_or(1.0), d.parse().unwrap_or(1.0));
                        } else if let Some(pts) = line.strip_prefix("0,").and_then(|l| l.split(',').nth(1)?.trim().parse::<f64>().ok()) {
                            tell.send(pts * base.0 / base.1).ok();
                        }
                    }
                });
                let begins = told.recv_timeout(Duration::from_secs(15)).map_err(|_| failed())?;
                let next = ((begins - film.start) * film.rate.0 as f64 / film.rate.1 as f64).round().max(0.0) as u64;
                let mut decoder = Decoder::new().ok_or_else(failed)?;
                sets.iter().for_each(|n| decoder.send(n, &mut Vec::new()));
                let bluray = BluRay { decoder, units: Splitter::default(), ready: VecDeque::new(), started: false, ended: false };
                Ok(Self { child, out, next, bluray: Some(bluray) })
            }
        }
    }

    /// Decode the next frame into `frame`. False at the end of the film.
    fn step(&mut self, frame: &mut [u8]) -> Result<bool> {
        self.next += 1;
        let Some(b) = &mut self.bluray else {
            return match self.out.read_exact(frame) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
                Err(e) => Err(e),
            };
        };
        let mut chunk = vec![0; 1 << 16];
        while b.ready.is_empty() && !b.ended {
            let n = self.out.read(&mut chunk)?;
            let mut got = Vec::new();
            let mut send = |unit: &[u8]| b.decoder.send(unit, &mut got);
            if n > 0 {
                b.units.push(&chunk[..n], &mut send);
            } else {
                b.units.finish(&mut send);
                b.decoder.finish(&mut got);
                b.ended = true;
            }
            for picture in got {
                b.started |= picture.sent == 0;
                if b.started && picture.data.len() == frame.len() {
                    b.ready.push_back(picture);
                }
            }
        }
        let Some(picture) = b.ready.pop_front() else { return Ok(false) };
        frame.copy_from_slice(&picture.data);
        Ok(true)
    }
}

const MARK: &[u8] = b"FRAME\n";

/// The joined film as one long file in the YUV4MPEG2 format.
pub struct Eyes {
    film: Film,
    header: Vec<u8>,
    at: u64,
    feed: Option<Feed>,
    /// The decoded frame and its number.
    frame: Vec<u8>,
    holds: Option<u64>,
}

impl Eyes {
    pub fn new(film: Film) -> Self {
        let mut frame = MARK.to_vec();
        frame.resize(MARK.len() + film.frame_size(), 0);
        Self { header: film.header(), film, at: 0, feed: None, frame, holds: None }
    }

    /// Have frame `want` ready. False when the film ends before it.
    fn fetch(&mut self, want: u64) -> Result<bool> {
        if self.holds == Some(want) {
            return Ok(true);
        }
        if want >= self.film.frames {
            return Ok(false);
        }
        // Going on is quicker than starting again when the frame is close.
        let near = (self.film.rate.0 / self.film.rate.1 + 1) * 2;
        if !self.feed.as_ref().is_some_and(|f| f.next <= want && want - f.next <= near) {
            self.feed = None;
            self.feed = Some(Feed::new(&self.film, want)?);
        }
        let Some(feed) = &mut self.feed else { return Ok(false) };
        self.holds = None;
        loop {
            let number = feed.next;
            if !feed.step(&mut self.frame[MARK.len()..])? {
                return Ok(false);
            }
            if number >= want {
                self.holds = Some(want);
                return Ok(true);
            }
        }
    }
}

impl Read for Eyes {
    fn read(&mut self, to: &mut [u8]) -> Result<usize> {
        let head = self.header.len() as u64;
        let from = if self.at < head {
            &self.header[self.at as usize..]
        } else {
            let (number, offset) = ((self.at - head) / self.frame.len() as u64, (self.at - head) % self.frame.len() as u64);
            if !self.fetch(number)? {
                return Ok(0);
            }
            &self.frame[offset as usize..]
        };
        let n = from.len().min(to.len());
        to[..n].copy_from_slice(&from[..n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Eyes {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        self.at = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(n) => self.at.saturating_add_signed(n),
            SeekFrom::End(n) => self.size().saturating_add_signed(n),
        };
        Ok(self.at)
    }
}

impl Source for Eyes {
    fn size(&self) -> u64 {
        self.header.len() as u64 + self.film.frames * self.frame.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_dump() {
        assert_eq!(from_dump("\n00000000: 0164 0028 ff  .d.(.\n00000010: 6d76 6343                                mvcC\n"), [1, 0x64, 0, 0x28, 0xff, 0x6d, 0x76, 0x63, 0x43]);
    }

    #[test]
    fn recognises_spatial_video() {
        let mut probe = serde_json::json!({"streams": [{"codec_name": "hevc", "width": 1920, "height": 1080, "avg_frame_rate": "30/1", "duration": "2.0", "pix_fmt": "yuv420p", "view_ids_available": "0,1", "view_pos_available": "right,left"}]});
        let film = find("/a.mov", &probe).unwrap();
        assert_eq!((film.frames, film.eye(), film.format()), (60, (1920, 1080), "MV-HEVC"));
        assert_eq!(film.kind, Kind::Spatial("vpos:left".into(), "vpos:right".into()));
        let head = film.header().len() as u64;
        assert_eq!(Eyes::new(film).size(), head + 60 * (6 + 3840 * 1080 * 3 / 2));
        probe["streams"][0]["view_ids_available"] = "0".into();
        assert!(find("/a.mov", &probe).is_none());
    }

    /// Seeking must give the same pictures as playing. Needs a real file: TOPPLAYER_LAYERED=film.mkv cargo test -- --ignored
    #[test]
    #[ignore]
    fn seeks_to_the_exact_frame() {
        let file = std::env::var("TOPPLAYER_LAYERED").expect("a film with a second eye");
        let film = find(&file, &crate::stereo::probe(&file).unwrap()).expect("second eye");
        let mut eyes = Eyes::new(film);
        let size = eyes.frame.len() as u64;
        let head = eyes.header.len() as u64;
        let sum = |data: &[u8]| data.iter().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(*b)));
        let mut at = |n: u64| {
            eyes.seek(SeekFrom::Start(head + n * size)).unwrap();
            let mut frame = vec![0; size as usize];
            eyes.read_exact(&mut frame).unwrap();
            assert_eq!(&frame[..6], MARK);
            sum(&frame)
        };
        let straight: Vec<u64> = (0..90).map(&mut at).collect();
        // Far jumps in between force a fresh start.
        for n in [33, 80, 1, 47, 64, 16, 15, 17, 89] {
            at(900);
            assert_eq!(at(n), straight[n as usize], "frame {n}");
        }
    }
}
