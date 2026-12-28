//! Signalling rows of COMPAT that WP5 wires (spec 04 §1-2): SAR (Q9), the BT.709 colour
//! description for RGB input only (Q10), and AUD with primary_pic_type (Q7), read back by
//! FFmpeg's `trace_headers`, and the streams decode bit-exactly.

mod common;

use avocet::{Colorspace, Encoder, Preset, Setup, Tune};
use avocet_core::params::{ColourDescription, KeyintSetting, Settings, TuneSet, X264_DEFAULT_FPS};
use avocet_harness::pattern::{self, Pattern};
use avocet_harness::trace::{field, first};
use common::api::{encode, packed, yuv_layout};
use common::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_trace, openh264_decode};

const W: usize = 48;
const H: usize = 32;

fn settings(f: impl FnOnce(&mut Settings)) -> Setup {
    let mut s = Settings::new(
        avocet_core::params::Preset::Ultrafast,
        TuneSet::NONE,
        X264_DEFAULT_FPS,
        true,
    );
    s.keyint = Some(KeyintSetting::Frames(1));
    s.qp = Some(28);
    s.reconstruction = true;
    f(&mut s);
    Setup::from_settings(s)
}

fn i420_stream(enc: Encoder) -> avocet_harness::run::Encoded {
    let frames: Vec<_> = (0..2)
        .map(|f| yuv_layout(&pattern::render(Pattern::Gradient, W as u32, H as u32, f), W, H, "i420"))
        .collect();
    encode(enc, &frames)
}

fn trace_and_decode(enc: &avocet_harness::run::Encoded) -> Vec<(String, i64)> {
    let bin = ffmpeg().expect("these checks read the stream with FFmpeg");
    assert_same("ffmpeg", &ffmpeg_decode(&bin, &enc.stream), &enc.recon, W, H);
    assert_same("openh264", &openh264_decode(enc, W, H), &enc.recon, W, H);
    ffmpeg_trace(&bin, &enc.stream)
}

#[test]
fn sar_written() {
    let none = trace_and_decode(&i420_stream(
        settings(|_| {})
            .build(Colorspace::I420, W as i32, H as i32)
            .expect("builds"),
    ));
    assert_eq!(first(&none, "aspect_ratio_info_present_flag"), 0, "absent when unknown");
    for (sar, idc, ext) in [
        ((1, 1), 1, None),
        ((64, 45), 255, Some((64, 45))),
        ((10, 20), 255, Some((1, 2))),
    ] {
        let enc = settings(|s| s.signal.sar = Some(sar))
            .build(Colorspace::I420, W as i32, H as i32)
            .expect("builds");
        let t = trace_and_decode(&i420_stream(enc));
        assert_eq!(
            (
                first(&t, "aspect_ratio_info_present_flag"),
                first(&t, "aspect_ratio_idc")
            ),
            (1, idc),
            "{sar:?}"
        );
        if let Some((sw, sh)) = ext {
            assert_eq!((first(&t, "sar_width"), first(&t, "sar_height")), (sw, sh));
        }
    }
}

#[test]
fn signal_type_rgb_only() {
    let yuv = trace_and_decode(&i420_stream(
        settings(|_| {})
            .build(Colorspace::I420, W as i32, H as i32)
            .expect("builds"),
    ));
    assert_eq!(
        first(&yuv, "video_signal_type_present_flag"),
        0,
        "4:2:0 input: nothing signalled"
    );
    let rgb = encode(
        settings(|_| {})
            .build(Colorspace::RGB, W as i32, H as i32)
            .expect("builds"),
        &[packed(W, H, 3, 0)],
    );
    let t = trace_and_decode(&rgb);
    assert_eq!(first(&t, "video_signal_type_present_flag"), 1);
    assert_eq!((first(&t, "video_format"), first(&t, "video_full_range_flag")), (5, 0));
    let colour = ["colour_primaries", "transfer_characteristics", "matrix_coefficients"].map(|f| first(&t, f));
    assert_eq!(colour, [1, 1, 1], "BT.709");
    let pc = ColourDescription {
        primaries: 9,
        transfer: 16,
        matrix: 9,
    };
    let given = settings(|s| {
        s.signal.colour = Some(pc);
        s.signal.full_range = Some(true);
        s.signal.chroma_loc = Some(2);
    });
    let t = trace_and_decode(&encode(
        given.build(Colorspace::RGB, W as i32, H as i32).expect("builds"),
        &[packed(W, H, 3, 0)],
    ));
    let colour = ["colour_primaries", "transfer_characteristics", "matrix_coefficients"].map(|f| first(&t, f));
    assert_eq!(
        (colour, first(&t, "video_full_range_flag")),
        ([9, 16, 9], 1),
        "the caller's values win"
    );
    assert_eq!(first(&t, "chroma_sample_loc_type_top_field"), 2);
}

#[test]
fn aud_primary_pic_type() {
    let enc = settings(|s| s.aud = true)
        .build(Colorspace::I420, W as i32, H as i32)
        .expect("builds");
    let t = trace_and_decode(&i420_stream(enc));
    assert_eq!(
        field(&t, "primary_pic_type"),
        [0, 0],
        "one AUD per access unit, I pictures"
    );
    let gop = settings(|s| {
        s.aud = true;
        s.keyint = Some(KeyintSetting::Frames(2));
    });
    let t = trace_and_decode(&i420_stream(
        gop.build(Colorspace::I420, W as i32, H as i32).expect("builds"),
    ));
    assert_eq!(field(&t, "primary_pic_type"), [0, 1], "Table 7-5: I, then I and P");
    let plain = trace_and_decode(&i420_stream(
        settings(|_| {})
            .build(Colorspace::I420, W as i32, H as i32)
            .expect("builds"),
    ));
    assert!(field(&plain, "primary_pic_type").is_empty(), "no AUD unless asked");
}

/// Q36 / C33: whole MB rows split evenly; at 1080p (68 rows) four slices start at MB 0,
/// 2040, 4080 and 6120 (spec 04 §4), and the stream still decodes bit-exactly.
#[test]
fn slice_layout_matches() {
    let (w, h) = (1920, 1080);
    let enc = Setup::preset(Preset::Ultrafast, Tune::None, false, true)
        .reconstruction(true)
        .max_keyframe_interval(1)
        .qp(40)
        .slices(std::num::NonZeroU16::new(4).expect("4"))
        .build(Colorspace::I420, w as i32, h as i32)
        .expect("builds");
    let frame = yuv_layout(
        &pattern::render(Pattern::Noise { seed: 9 }, w as u32, h as u32, 0),
        w,
        h,
        "i420",
    );
    let enc = encode(enc, &[frame]);
    let bin = ffmpeg().expect("these checks read the stream with FFmpeg");
    assert_same("ffmpeg", &ffmpeg_decode(&bin, &enc.stream), &enc.recon, w, h);
    assert_same("openh264", &openh264_decode(&enc, w, h), &enc.recon, w, h);
    assert_eq!(
        field(&ffmpeg_trace(&bin, &enc.stream), "first_mb_in_slice"),
        [0, 2040, 4080, 6120]
    );
}

/// Q17: the least capable profile covering the tools in use. ultrafast with
/// CAVLC and no B pictures is Constrained Baseline; `--8x8dct` makes it High (no constraint flags, transform_8x8_mode_flag 1);
/// QP 0 and CRF < 1 are High 4:4:4 Predictive with transform bypass (Q25, spec 04 §7).
#[test]
fn auto_profile() {
    let flags = |t: &[(String, i64)]| {
        (0..6)
            .map(|i| first(t, &format!("constraint_set{i}_flag")))
            .collect::<Vec<_>>()
    };
    let cavlc = settings(|s| s.cabac = Some(false));
    let base = trace_and_decode(&i420_stream(
        cavlc.build(Colorspace::I420, W as i32, H as i32).expect("builds"),
    ));
    assert_eq!(
        (first(&base, "profile_idc"), flags(&base)),
        (66, vec![1, 1, 0, 0, 0, 0])
    );
    assert!(field(&base, "transform_8x8_mode_flag").is_empty());
    let high = settings(|s| s.dct8x8 = Some(true));
    let t = trace_and_decode(&i420_stream(
        high.build(Colorspace::I420, W as i32, H as i32).expect("builds"),
    ));
    assert_eq!((first(&t, "profile_idc"), flags(&t)), (100, vec![0; 6]));
    let sps = ["chroma_format_idc", "bit_depth_luma_minus8", "bit_depth_chroma_minus8"].map(|f| first(&t, f));
    assert_eq!(sps, [1, 0, 0]);
    assert_eq!(first(&t, "qpprime_y_zero_transform_bypass_flag"), 0);
    assert_eq!(first(&t, "seq_scaling_matrix_present_flag"), 0);
    assert_eq!(first(&t, "transform_8x8_mode_flag"), 1);
    assert_eq!(first(&t, "pic_scaling_matrix_present_flag"), 0);
    assert_eq!(first(&t, "second_chroma_qp_index_offset"), 0);
    let main = Some(avocet_core::params::ProfileCap::Main);
    let capped = settings(|s| (s.dct8x8, s.profile, s.cabac) = (Some(true), main, Some(false)));
    let t = trace_and_decode(&i420_stream(
        capped.build(Colorspace::I420, W as i32, H as i32).expect("builds"),
    ));
    assert_eq!(first(&t, "profile_idc"), 66, "a main cap removes the 8x8 transform");
}

/// Q25 / Q20: lossless (QP 0, or CRF below 1) as x264 signals it: High 4:4:4 Predictive,
/// 4:2:0, qpprime_y_zero_transform_bypass_flag 1, pic_init_qp 0, no 8x8 extension in the PPS
/// unless the 8x8 transform is on; the decode equals the source.
#[test]
fn lossless_signalling() {
    let frames: Vec<_> = (0..2)
        .map(|f| pattern::render(Pattern::Noise { seed: f }, W as u32, H as u32, f))
        .collect();
    let bin = ffmpeg().expect("these checks read the stream with FFmpeg");
    for (what, setup) in [
        ("qp 0", settings(|s| s.qp = Some(0))),
        ("crf 0.5", settings(|s| (s.qp, s.crf) = (None, Some(0.5)))),
        ("qp 0 + 8x8dct", settings(|s| (s.qp, s.dct8x8) = (Some(0), Some(true)))),
    ] {
        let enc = setup.build(Colorspace::I420, W as i32, H as i32).expect("builds");
        let enc = encode(
            enc,
            &frames.iter().map(|f| yuv_layout(f, W, H, "i420")).collect::<Vec<_>>(),
        );
        assert_eq!(enc.recon, frames.concat(), "{what}: reconstruction is the source");
        assert_same(what, &ffmpeg_decode(&bin, &enc.stream), &frames.concat(), W, H);
        let t = ffmpeg_trace(&bin, &enc.stream);
        assert_eq!(first(&t, "profile_idc"), 244, "{what}");
        assert_eq!(first(&t, "chroma_format_idc"), 1, "{what}");
        assert_eq!(first(&t, "qpprime_y_zero_transform_bypass_flag"), 1, "{what}");
        assert_eq!(first(&t, "pic_init_qp_minus26"), -26, "{what}");
        let flags = field(&t, "transform_8x8_mode_flag");
        if what.contains("8x8") {
            assert!(!flags.is_empty() && flags.iter().all(|&f| f == 1), "{what}: {flags:?}");
        } else {
            assert!(flags.is_empty(), "{what}: the PPS ends before the High extension");
        }
    }
}
