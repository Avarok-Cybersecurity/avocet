//! The stream as FFmpeg's `trace_headers` reads it (a black-box parser, proof plan 4.1):
//! every syntax element of every NAL header as (name, value), in stream order.

use std::path::PathBuf;
use std::process::Command;

/// `AVOCET_FFMPEG` or `ffmpeg` on `PATH` (test-only lookup, as in the conformance suite);
/// it must run.
fn ffmpeg() -> PathBuf {
    std::env::var_os("AVOCET_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from)
}

pub fn trace(stream: &[u8]) -> Vec<(String, i64)> {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("s.264");
    std::fs::write(&path, stream).expect("write stream");
    let out = Command::new(ffmpeg())
        .args(["-hide_banner", "-nostdin", "-v", "trace", "-f", "h264", "-i"])
        .arg(&path)
        .args(["-c", "copy", "-bsf:v", "trace_headers", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs (set AVOCET_FFMPEG)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    avocet_harness::trace::parse(&String::from_utf8_lossy(&out.stderr))
}

pub use avocet_harness::trace::{field, first};
