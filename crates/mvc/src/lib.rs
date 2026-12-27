//! Decodes H.264 with two views, as on 3D Blu-ray, into side by side pictures.

use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};

#[repr(C)]
struct Format {
    chroma: u8,
    depth: u8,
    width: u16,
    height: u16,
    stride_luma: u16,
    stride_chroma: u16,
    crop: [u16; 4],
    reorder: u8,
    buffers: u8,
    two_views: u8,
    reserved: [u8; 11],
}

#[repr(C)]
struct Frame {
    flags: u32,
    decode_order: u32,
    display_order: i64,
    samples: [*const u8; 3],
    second: [*const u8; 3],
    frame_ref: *mut c_void,
    alloc_ref: *mut c_void,
    alloc_ref_second: *mut c_void,
    format: Format,
    reserved: [u8; 32],
}

#[repr(C)]
struct Settings {
    log: *const c_void,
    log_data: *mut c_void,
    nal: *const c_void,
    nal_data: *mut c_void,
    alloc: *const c_void,
    free: *const c_void,
    alloc_data: *mut c_void,
    flags: u32,
    threads: u8,
    max_level: u8,
    verbosity: u8,
    min_reorder: i8,
    reserved: [u8; 32],
}

unsafe extern "C" {
    fn edge264_open(out: *mut *mut c_void, settings: *const Settings) -> c_int;
    fn edge264_close(decoder: *mut *mut c_void);
    fn edge264_end_stream(decoder: *mut c_void);
    fn edge264_decode_nal(decoder: *mut c_void, data: *const u8, size: usize, nal_ref: *mut c_void, frame_ref: *mut c_void) -> c_int;
    fn edge264_get_frame(decoder: *mut c_void, out: *mut Frame) -> c_int;
}

const FULL: c_int = 3;
const DRAIN: c_int = 4;

/// Both eyes next to each other, as planar 4:2:0 with 8 bits.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// Size of one eye.
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    /// Number of the frame in the order it was sent, from 0.
    pub sent: usize,
    /// False when the second view is missing, so both eyes show the first.
    pub two_views: bool,
}

pub struct Decoder {
    raw: *mut c_void,
    frames: usize,
}

// The library allows any thread, one at a time, which `&mut self` ensures.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new() -> Option<Self> {
        let settings = Settings { log: null(), log_data: null_mut(), nal: null(), nal_data: null_mut(), alloc: null(), free: null(), alloc_data: null_mut(), flags: 0, threads: 1, max_level: 0, verbosity: 0, min_reorder: 0, reserved: [0; 32] };
        let mut raw = null_mut();
        (unsafe { edge264_open(&mut raw, &settings) } == 0).then_some(Self { raw, frames: 0 })
    }

    /// Send one NAL unit without its start code. Damaged or unknown units are skipped.
    pub fn send(&mut self, nal: &[u8], out: &mut Vec<Picture>) {
        let Some(first) = nal.first() else { return };
        // A first slice of the main view starts a new frame: its slice header begins with address 0, a single 1 bit.
        if matches!(first & 31, 1 | 5) && nal.get(1).is_some_and(|b| b & 0x80 != 0) {
            self.frames += 1;
        }
        let number = self.frames as *mut c_void;
        // Blocked while the decoder is full, so take a frame out and try again.
        for _ in 0..64 {
            let code = unsafe { edge264_decode_nal(self.raw, nal.as_ptr(), nal.len(), null_mut(), number) };
            let taken = self.take(out);
            if !(code == FULL || code == DRAIN) || taken == 0 {
                break;
            }
        }
    }

    /// No more data: take out the frames still waiting for their turn.
    pub fn finish(&mut self, out: &mut Vec<Picture>) {
        unsafe { edge264_end_stream(self.raw) };
        self.take(out);
    }

    fn take(&mut self, out: &mut Vec<Picture>) -> usize {
        let before = out.len();
        loop {
            let mut frame = unsafe { std::mem::zeroed::<Frame>() };
            if unsafe { edge264_get_frame(self.raw, &mut frame) } != 0 {
                return out.len() - before;
            }
            let f = &frame.format;
            let (w, h) = (f.width as usize, f.height as usize);
            let two_views = f.two_views != 0 && !frame.second[0].is_null();
            let mut data = Vec::with_capacity(w * h * 3);
            for plane in 0..3 {
                let (pw, ph, stride) = if plane == 0 { (w, h, f.stride_luma as usize) } else { (w / 2, h / 2, f.stride_chroma as usize) };
                let left = frame.samples[plane];
                let right = if two_views { frame.second[plane] } else { left };
                for y in 0..ph {
                    for eye in [left, right] {
                        // The planes stay valid until the next call to the decoder.
                        data.extend_from_slice(unsafe { std::slice::from_raw_parts(eye.add(y * stride), pw) });
                    }
                }
            }
            out.push(Picture { width: w, height: h, data, sent: (frame.frame_ref as usize).saturating_sub(1), two_views });
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { edge264_close(&mut self.raw) }
    }
}

/// Splits a stream with start codes into NAL units, as the data comes in.
#[derive(Default)]
pub struct Splitter {
    data: Vec<u8>,
    /// How far the search for the next start code got.
    looked: usize,
}

impl Splitter {
    pub fn push(&mut self, bytes: &[u8], mut each: impl FnMut(&[u8])) {
        self.data.extend_from_slice(bytes);
        let mut start = 0;
        let mut i = self.looked;
        while i + 3 <= self.data.len() {
            if self.data[i + 2] > 1 {
                i += 3;
            } else if self.data[i..i + 3] == [0, 0, 1] {
                unit(&self.data[start..i], &mut each);
                (start, i) = (i + 3, i + 3);
            } else {
                i += 1;
            }
        }
        self.data.drain(..start);
        self.looked = i.saturating_sub(start).min(self.data.len());
    }

    pub fn finish(&mut self, mut each: impl FnMut(&[u8])) {
        unit(&std::mem::take(&mut self.data), &mut each);
        self.looked = 0;
    }
}

fn unit(data: &[u8], each: &mut impl FnMut(&[u8])) {
    // Zeros before a start code are not part of the unit.
    let end = data.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    if end > 0 {
        each(&data[..end]);
    }
}

/// The parameter sets for the second view that MakeMKV stores after the normal ones, in an "mvcC" part.
pub fn second_view_sets(extradata: &[u8]) -> Vec<Vec<u8>> {
    let Some(at) = extradata.windows(4).position(|w| w == b"mvcC") else { return Vec::new() };
    let read = || -> Option<Vec<Vec<u8>>> {
        let mut rest = extradata.get(at + 4 + 5..)?;
        let mut out = Vec::new();
        for mask in [31, 255] {
            let (count, tail) = rest.split_first()?;
            rest = tail;
            for _ in 0..count & mask {
                let size = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize;
                out.push(rest.get(2..2 + size)?.to_vec());
                rest = &rest[2 + size..];
            }
        }
        Some(out)
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_in_any_pieces() {
        let stream = [0, 0, 0, 1, 0x67, 5, 0, 3, 0, 0, 1, 0x68, 0, 0, 2, 0, 0, 0, 1, 0x65, 9, 9];
        for piece in 1..stream.len() {
            let (mut s, mut got) = (Splitter::default(), Vec::new());
            stream.chunks(piece).for_each(|c| s.push(c, |n| got.push(n.to_vec())));
            s.finish(|n| got.push(n.to_vec()));
            assert_eq!(got, [vec![0x67, 5, 0, 3], vec![0x68, 0, 0, 2], vec![0x65, 9, 9]], "pieces of {piece}");
        }
    }

    #[test]
    fn finds_second_view_sets() {
        let mut data = vec![1, 100, 0, 40, 255, 0xe0, 0, 0, 0, 0, 20];
        data.extend(b"mvcC");
        data.extend([1, 128, 0, 40, 255, 0xe1, 0, 3, 0x6f, 1, 2, 1, 0, 2, 0x68, 7]);
        assert_eq!(second_view_sets(&data), [vec![0x6f, 1, 2], vec![0x68, 7]]);
        assert!(second_view_sets(&data[..20]).is_empty());
        assert!(second_view_sets(b"").is_empty());
    }
}
