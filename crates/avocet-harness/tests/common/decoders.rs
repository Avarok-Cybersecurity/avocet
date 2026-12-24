//! The decoders the conformance tests compare against: FFmpeg's native H.264 decoder run as
//! a black-box process, and OpenH264 in-process through the `openh264` crate.

use super::flag;
use avocet_harness::run::Encoded;
use openh264::OpenH264API;
use openh264::decoder::{Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// `None` when `AVOCET_SKIP_FFMPEG=1`; otherwise the binary, which must run.
pub fn ffmpeg() -> Option<PathBuf> {
    if flag("AVOCET_SKIP_FFMPEG") {
        return None;
    }
    // Test-only fallback, documented in common/mod.rs: the binary on PATH.
    let bin = std::env::var_os("AVOCET_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
    let probe = Command::new(&bin)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match probe {
        Ok(s) if s.success() => Some(bin),
        other => panic!(
            "ffmpeg ({}) does not run ({other:?}); install it, point AVOCET_FFMPEG at it, or set AVOCET_SKIP_FFMPEG=1",
            bin.display()
        ),
    }
}

fn run_ffmpeg(bin: &PathBuf, stream: &[u8], args: &[&str]) -> (Vec<u8>, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("stream.264");
    std::fs::File::create(&path)
        .and_then(|mut f| f.write_all(stream))
        .expect("write stream");
    // Probing the whole stream: with less, a short high-rate stream makes the demuxer warn
    // that it cannot estimate the frame rate, which is about the probe, not the stream.
    let probesize = (stream.len() + 1).max(32).to_string();
    let out = Command::new(bin)
        .args(["-hide_banner", "-nostdin", "-probesize", &probesize, "-f", "h264", "-i"])
        .arg(&path)
        .args(args)
        .output()
        .expect("run ffmpeg");
    assert!(
        out.status.success(),
        "ffmpeg {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Decoded frames as concatenated cropped I420, and anything ffmpeg said at level error.
pub fn ffmpeg_decode(bin: &PathBuf, stream: &[u8]) -> Vec<u8> {
    let (yuv, log) = run_ffmpeg(
        bin,
        stream,
        &["-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"],
    );
    assert!(log.trim().is_empty(), "ffmpeg reported while decoding: {log}");
    yuv
}

/// `trace_headers` must parse every NAL unit without a warning or an error, and a plain
/// decode to null must print nothing (4.1).
pub fn ffmpeg_headers_clean(bin: &PathBuf, stream: &[u8]) {
    let (_, log) = run_ffmpeg(
        bin,
        stream,
        &[
            "-v",
            "warning",
            "-c",
            "copy",
            "-bsf:v",
            "trace_headers",
            "-f",
            "null",
            "-",
        ],
    );
    assert!(log.trim().is_empty(), "trace_headers reported: {log}");
    let (_, log) = run_ffmpeg(bin, stream, &["-v", "error", "-f", "null", "-"]);
    assert!(log.trim().is_empty(), "decode to null reported: {log}");
}

/// The stream's header fields as `trace_headers` prints them.
pub fn ffmpeg_trace(bin: &PathBuf, stream: &[u8]) -> Vec<(String, i64)> {
    let (_, log) = run_ffmpeg(
        bin,
        stream,
        &[
            "-v",
            "trace",
            "-c",
            "copy",
            "-bsf:v",
            "trace_headers",
            "-f",
            "null",
            "-",
        ],
    );
    avocet_harness::trace::parse(&log)
}

fn append_cropped(out: &mut Vec<u8>, frame: &impl YUVSource, width: usize, height: usize) {
    let (sy, su, sv) = frame.strides();
    for (plane, stride, w, h) in [
        (frame.y(), sy, width, height),
        (frame.u(), su, width / 2, height / 2),
        (frame.v(), sv, width / 2, height / 2),
    ] {
        for row in 0..h {
            out.extend_from_slice(&plane[row * stride..row * stride + w]);
        }
    }
}

/// The largest access unit OpenH264 0.9.10 accepts: one byte more fails with
/// dsOutOfMemory (measured; see docs/design/09-wp3-record.md).
pub const OPENH264_MAX_ACCESS_UNIT: usize = 7_077_886;

/// `au`, or, when it is larger than OpenH264 accepts, `au` without as many trailing
/// cabac_zero_words (0x000003, 9.3.4.6) as it takes to fit. Those words carry no data; the
/// slice data OpenH264 decodes is unchanged.
fn fit_openh264(au: &[u8]) -> &[u8] {
    let mut len = au.len();
    while len > OPENH264_MAX_ACCESS_UNIT && au[..len].ends_with(&[0, 0, 3]) {
        len -= 3;
    }
    assert!(
        len <= OPENH264_MAX_ACCESS_UNIT,
        "a {len}-byte access unit is too large for OpenH264"
    );
    if len < au.len() {
        eprintln!(
            "openh264: {} cabac_zero_words held back from a {}-byte access unit",
            (au.len() - len) / 3,
            au.len()
        );
    }
    &au[..len]
}

/// OpenH264, fed one access unit at a time, in output order. Every frame must report the
/// cropped size. The crate's default flushes a picture after every access unit, which hands
/// pictures out in decoding order and, with B pictures, runs out of picture buffers
/// (dsOutOfMemory on x264's own B streams too); without it OpenH264 reorders as the stream's
/// VUI says and `flush_remaining` returns the last pictures.
pub fn openh264_decode(enc: &Encoded, width: usize, height: usize) -> Vec<u8> {
    let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    let mut decoder = Decoder::with_api_config(OpenH264API::from_source(), config).expect("OpenH264 decoder");
    let mut out = Vec::new();
    for au in &enc.access_units {
        let picture = decoder
            .decode(fit_openh264(&enc.stream[au.clone()]))
            .expect("OpenH264 rejected an access unit");
        if let Some(frame) = picture {
            assert_eq!(frame.dimensions(), (width, height), "OpenH264 frame size");
            append_cropped(&mut out, &frame, width, height);
        }
    }
    for frame in decoder.flush_remaining().expect("OpenH264 flush") {
        assert_eq!(frame.dimensions(), (width, height), "OpenH264 frame size");
        append_cropped(&mut out, &frame, width, height);
    }
    out
}

/// Byte-exact comparison that names the first differing frame, plane and sample.
pub fn assert_same(what: &str, got: &[u8], want: &[u8], width: usize, height: usize) {
    if got == want {
        return;
    }
    let frame = width * height * 3 / 2;
    assert_eq!(
        got.len(),
        want.len(),
        "{what}: {} bytes, the reconstruction has {} ({} frames of {frame})",
        got.len(),
        want.len(),
        want.len() / frame
    );
    let at = got
        .iter()
        .zip(want)
        .position(|(a, b)| a != b)
        .expect("lengths equal and contents differ");
    let (f, rest) = (at / frame, at % frame);
    let (plane, off) = if rest < width * height {
        ("Y", rest)
    } else if rest < width * height * 5 / 4 {
        ("Cb", rest - width * height)
    } else {
        ("Cr", rest - width * height * 5 / 4)
    };
    let w = if plane == "Y" { width } else { width / 2 };
    panic!(
        "{what}: frame {f} plane {plane} sample ({}, {}) is {} but the reconstruction has {}",
        off % w,
        off / w,
        got[at],
        want[at]
    );
}

/// Every check of 4.1 for one stream: `trace_headers` and a null decode print nothing, and
/// both decoders reproduce the reconstruction byte for byte. FFmpeg is skipped when `bin` is
/// `None` (`AVOCET_SKIP_FFMPEG=1`).
pub fn verify(what: &str, enc: &Encoded, width: usize, height: usize, bin: Option<&PathBuf>) {
    if let Some(bin) = bin {
        ffmpeg_headers_clean(bin, &enc.stream);
        assert_same(
            &format!("ffmpeg, {what}"),
            &ffmpeg_decode(bin, &enc.stream),
            &enc.recon,
            width,
            height,
        );
    }
    assert_same(
        &format!("openh264, {what}"),
        &openh264_decode(enc, width, height),
        &enc.recon,
        width,
        height,
    );
}
