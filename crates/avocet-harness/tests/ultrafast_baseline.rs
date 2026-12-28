//! Constrained Baseline from the ultrafast preset, whose own row codes CABAC: a caller who caps
//! the profile at Baseline, or asks for zerolatency, and names no entropy coder gets a CAVLC
//! stream without B slices that both decoders reproduce.

mod common;

use avocet::{Colorspace, Preset, Setup, Tune};
use avocet_harness::pattern::{self, Pattern};
use avocet_harness::trace::{field, first};
use common::api::{encode, yuv_layout};
use common::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_trace, openh264_decode};

const W: usize = 176;
const H: usize = 144;

fn check(name: &str, setup: Setup) {
    let frames: Vec<_> = (0..7)
        .map(|f| yuv_layout(&pattern::render(Pattern::Gradient, W as u32, H as u32, f), W, H, "i420"))
        .collect();
    let enc = setup
        .qp(26)
        .reconstruction(true)
        .build(Colorspace::I420, W as i32, H as i32)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let enc = encode(enc, &frames);
    let bin = ffmpeg().expect("these checks read the stream with FFmpeg");
    assert_same("ffmpeg", &ffmpeg_decode(&bin, &enc.stream), &enc.recon, W, H);
    assert_same("openh264", &openh264_decode(&enc, W, H), &enc.recon, W, H);
    let t = ffmpeg_trace(&bin, &enc.stream);
    let signalled = ["profile_idc", "constraint_set0_flag", "constraint_set1_flag"].map(|f| first(&t, f));
    assert_eq!(signalled, [66, 1, 1], "{name}: Constrained Baseline");
    assert!(
        field(&t, "entropy_coding_mode_flag").iter().all(|&v| v == 0),
        "{name}: CAVLC"
    );
    let slices = field(&t, "slice_type");
    assert!(slices.iter().any(|v| v % 5 == 0), "{name}: P slices");
    assert!(slices.iter().all(|v| v % 5 != 1), "{name}: no B slices");
}

#[test]
fn a_baseline_cap_codes_cavlc() {
    check(
        "baseline",
        Setup::preset(Preset::Ultrafast, Tune::None, false, false).baseline(),
    );
}

#[test]
fn zerolatency_codes_cavlc() {
    check("zerolatency", Setup::preset(Preset::Ultrafast, Tune::None, false, true));
}
