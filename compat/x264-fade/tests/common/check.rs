//! The fade stream's check: FFmpeg decodes it to 300 frames of 480x360, and every luma
//! sample of frame i is within 1 of the fade value floor(255 i / 300) taken to BT.709
//! limited range (avocet converts RGB input, COMPAT R34).

use std::path::PathBuf;
use std::process::Command;

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 360;
pub const FRAMES: usize = 300;

/// fade.rs's grey level for frame `i`, as 8-bit limited-range luma.
pub fn expected_luma(i: usize) -> u8 {
    let lum = (255.0 * (i as f64 / 300.0)).floor().min(255.0);
    (16.0 + 219.0 * lum / 255.0).round() as u8
}

fn ffmpeg() -> PathBuf {
    std::env::var_os("AVOCET_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from)
}

pub fn check_fade_stream(stream: &[u8]) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("fade.h264");
    std::fs::write(&path, stream).expect("write stream");
    let out = Command::new(ffmpeg())
        .args(["-hide_banner", "-nostdin", "-v", "error", "-f", "h264", "-i"])
        .arg(&path)
        .args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-"])
        .output()
        .expect("ffmpeg runs (set AVOCET_FFMPEG)");
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let frame = WIDTH * HEIGHT * 3 / 2;
    assert_eq!(out.stdout.len(), FRAMES * frame, "{FRAMES} frames of {WIDTH}x{HEIGHT}");
    for (i, f) in out.stdout.chunks(frame).enumerate() {
        let want = expected_luma(i);
        let worst = f[..WIDTH * HEIGHT]
            .iter()
            .map(|&y| y.abs_diff(want))
            .max()
            .expect("samples");
        assert!(worst <= 1, "frame {i}: luma off by {worst} from {want}");
    }
}
