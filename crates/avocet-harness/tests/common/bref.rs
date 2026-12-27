//! Shared parts of the middle-reference B tests (conformance_bref.rs, frame_threads_bref.rs):
//! the per-frame check against both decoders, and content with a scene cut.

use super::decoders::{assert_same, ffmpeg_decode, ffmpeg_headers_clean, openh264_decode};
use avocet_harness::pattern::{Pattern, render};
use avocet_harness::run::Encoded;
use std::path::PathBuf;

/// FNV-1a over each I420 frame of `yuv` (`w` x `h`), in output order.
pub fn frame_hashes(yuv: &[u8], w: usize, h: usize) -> Vec<u64> {
    yuv.chunks(w * h * 3 / 2)
        .map(|f| {
            f.iter().fold(0xcbf2_9ce4_8422_2325u64, |x, &b| {
                (x ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            })
        })
        .collect()
}

/// One decoder's output against the reconstruction, frame by frame: the frames whose hashes
/// differ are named, then the first differing sample.
fn same_frames(what: &str, decoded: &[u8], enc: &Encoded, w: usize, h: usize) {
    let (got, want) = (frame_hashes(decoded, w, h), frame_hashes(&enc.recon, w, h));
    if got != want {
        let bad: Vec<usize> = (0..got.len().max(want.len()))
            .filter(|&i| got.get(i) != want.get(i))
            .collect();
        eprintln!("{what}: frames {bad:?} differ (output order) of {}", want.len());
        assert_same(what, decoded, &enc.recon, w, h);
        panic!("{what}: frame hashes differ");
    }
}

/// `trace_headers` and a null decode print nothing, and FFmpeg (unless `bin` is `None`) and
/// OpenH264 reproduce the reconstruction, each frame's hash equal; the hashes are printed.
pub fn verify_frames(what: &str, enc: &Encoded, w: usize, h: usize, bin: Option<&PathBuf>) {
    if let Some(bin) = bin {
        ffmpeg_headers_clean(bin, &enc.stream);
        same_frames(&format!("ffmpeg, {what}"), &ffmpeg_decode(bin, &enc.stream), enc, w, h);
    }
    same_frames(&format!("openh264, {what}"), &openh264_decode(enc, w, h), enc, w, h);
    let hashes: Vec<String> = frame_hashes(&enc.recon, w, h)
        .iter()
        .map(|x| format!("{:08x}", x >> 32))
        .collect();
    eprintln!("{what}: {} frames match, {}", hashes.len(), hashes.join(" "));
}

/// `count` frames of `w` x `h`: a moving gradient, then from frame `cut` on one still
/// checkerboard, so that the frame `cut` is a scene cut and nothing after it is.
pub fn cut_frames(w: u32, h: u32, count: usize, cut: usize) -> Vec<Vec<u8>> {
    (0..count)
        .map(|i| {
            if i < cut {
                render(Pattern::Gradient, w, h, i as u32)
            } else {
                render(Pattern::Checker { cell: 8 }, w, h, 0)
            }
        })
        .collect()
}

/// Whether the elements of `trace` named `name` (array subscripts ignored) include `value`.
pub fn has(trace: &[(String, i64)], name: &str, value: i64) -> bool {
    trace
        .iter()
        .any(|(n, v)| *v == value && n.split('[').next() == Some(name))
}

/// nal_ref_idc of every B slice (slice_type 6) in `trace`, in stream order.
pub fn b_ref_idcs(trace: &[(String, i64)]) -> Vec<i64> {
    let mut idc = -1;
    let mut out = Vec::new();
    for (n, v) in trace {
        match n.as_str() {
            "nal_ref_idc" => idc = *v,
            "slice_type" if *v == 6 => out.push(idc),
            _ => {}
        }
    }
    out
}
