//! `fade.rs` from the x264 crate 0.5.0, unmodified, against avocet (proof plan 4.3).
//!
//! Environment: `AVOCET_X264_CRATE` names a local `x264-0.5.0.crate` (still SHA-checked)
//! instead of downloading it with `curl`; `AVOCET_FFMPEG` names the FFmpeg binary.

mod common;

use common::{build_fade, check_fade_stream, fade_source, run};

#[test]
fn fade_source_is_the_pinned_crate() {
    let src = fade_source();
    for item in [
        "use x264::{Colorspace, Encoder, Image};",
        "Encoder::builder()",
        "Image::rgb(",
        "encoder.flush()",
    ] {
        assert!(src.contains(item), "fade.rs uses {item}");
    }
}

#[test]
fn fade_compiles_unmodified() {
    let exe = build_fade();
    assert!(exe.is_file());
}

#[test]
fn fade_runs_and_decodes() {
    let (status, dir, stderr) = run(&build_fade());
    assert!(status.success(), "fade failed: {stderr}");
    check_fade_stream(&std::fs::read(dir.path().join("fade.h264")).expect("fade.h264"));
}

/// fade's frames through the configuration avocet builds today (ultrafast, all IDR, QP 20):
/// the checker accepts the stream. With `shift`, frame i carries frame i + shift's grey.
fn equivalent_stream(shift: usize) -> Vec<u8> {
    use common::check::{FRAMES, HEIGHT, WIDTH};
    use x264::{Colorspace, Image, Preset, Setup, Tune};
    let mut enc = Setup::preset(Preset::Ultrafast, Tune::None, false, true)
        .max_keyframe_interval(1)
        .qp(20)
        .fps(60, 1)
        .build(Colorspace::RGB, WIDTH as i32, HEIGHT as i32)
        .expect("builds today");
    let mut out = enc.headers().expect("headers").entirety().to_vec();
    for i in 0..FRAMES {
        let lum = (255.0 * ((i + shift) as f64 / 300.0)).floor().min(255.0) as u8;
        let canvas = vec![lum; WIDTH * HEIGHT * 3];
        let (data, _) = enc
            .encode((60 * i) as i64, Image::rgb(WIDTH as i32, HEIGHT as i32, &canvas))
            .expect("encode");
        out.extend_from_slice(data.entirety());
    }
    out
}

#[test]
fn fade_check_accepts_an_equivalent_stream() {
    check_fade_stream(&equivalent_stream(0));
}

#[test]
#[should_panic(expected = "luma off by")]
fn fade_check_rejects_a_shifted_fade() {
    check_fade_stream(&equivalent_stream(4));
}
