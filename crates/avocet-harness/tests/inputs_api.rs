//! Conformance for WP5's input path (proof plan 4.1.1, axis "Input"): every accepted layout,
//! through the x264 API, decodes in FFmpeg and OpenH264 to the encoder's reconstruction byte
//! for byte; the four 4:2:0 layouts give the same stream; packed RGB lands near its BT.709
//! luma.

mod common;

use avocet::{Colorspace, Encoding, Modifier, Preset, Setup, Tune};
use avocet_harness::pattern::{self, Pattern};
use common::api::{Frame, encode, packed, yuv_layout};
use common::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_headers_clean, openh264_decode};

const SIZES: [(usize, usize); 3] = [(176, 144), (18, 34), (1918, 1078)];

fn setup(qp: u8) -> Setup {
    Setup::preset(Preset::Ultrafast, Tune::None, false, true)
        .max_keyframe_interval(1)
        .qp(qp)
        .reconstruction(true)
}

fn check(name: &str, enc: &avocet_harness::run::Encoded, w: usize, h: usize) {
    if let Some(bin) = ffmpeg() {
        ffmpeg_headers_clean(&bin, &enc.stream);
        assert_same(
            &format!("ffmpeg, {name}"),
            &ffmpeg_decode(&bin, &enc.stream),
            &enc.recon,
            w,
            h,
        );
    }
    assert_same(
        &format!("openh264, {name}"),
        &openh264_decode(enc, w, h),
        &enc.recon,
        w,
        h,
    );
}

#[test]
fn input_layouts_decode_bit_exactly() {
    for (k, &(w, h)) in SIZES.iter().enumerate() {
        let qp = [14u8, 30, 45][k];
        let i420: Vec<Vec<u8>> = (0..2)
            .map(|f| pattern::render(Pattern::Noise { seed: k as u32 }, w as u32, h as u32, f))
            .collect();
        let mut streams = Vec::new();
        for (layout, csp) in [
            ("i420", Colorspace::I420),
            ("yv12", Colorspace::YV12),
            ("nv12", Colorspace::NV12),
            ("nv21", Colorspace::NV21),
        ] {
            let frames: Vec<Frame> = i420.iter().map(|f| yuv_layout(f, w, h, layout)).collect();
            let enc = encode(setup(qp).build(csp, w as i32, h as i32).expect("builds"), &frames);
            check(&format!("{layout} {w}x{h}"), &enc, w, h);
            streams.push(enc.stream);
        }
        assert!(
            streams.windows(2).all(|p| p[0] == p[1]),
            "{w}x{h}: the 4:2:0 layouts give one stream"
        );
        for (csp, bpp) in [(Colorspace::RGB, 3), (Colorspace::BGR, 3), (Colorspace::BGRA, 4)] {
            for flip in [false, true] {
                let e = Encoding::from(csp);
                let e = if flip {
                    e.add_modifier(Modifier::VerticalFlip)
                } else {
                    e
                };
                let frames: Vec<Frame> = (0..2).map(|s| packed(w, h, bpp, s)).collect();
                let enc = encode(setup(qp).build(e, w as i32, h as i32).expect("builds"), &frames);
                check(&format!("{csp:?} flip {flip} {w}x{h}"), &enc, w, h);
            }
        }
    }
}

/// RGB input is converted, not mangled: at QP 10 the reconstruction's luma stays within a
/// few levels of the BT.709 luma of the source pixels.
#[test]
fn rgb_reconstruction_tracks_bt709_luma() {
    let (w, h) = (64, 48);
    let frame = packed(w, h, 3, 1);
    let enc = encode(
        setup(10).build(Colorspace::RGB, w as i32, h as i32).expect("builds"),
        std::slice::from_ref(&frame),
    );
    let rgb = &frame[0].0;
    let mut worst = 0u8;
    for i in 0..w * h {
        let (r, g, b) = (
            f64::from(rgb[3 * i]),
            f64::from(rgb[3 * i + 1]),
            f64::from(rgb[3 * i + 2]),
        );
        let want = (16.0 + 219.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0).round() as u8;
        worst = worst.max(enc.recon[i].abs_diff(want));
    }
    assert!(worst <= 6, "luma off by {worst}");
}
