//! B pictures chosen by content (`Params::b_choice`): a camera's noisy, steady motion gets them,
//! scrolling text and cuts get none, and the streams decode to the reconstruction in both
//! decoders at odd sizes and at every thread count.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::encoder::FrameKind;
use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::run::{self, Encoded};
use common::decoders::{ffmpeg, verify};
use common::threads::assert_invariant;

const FPS: Fps = Fps { num: 25, den: 1 };
const FRAMES: usize = 13;

fn hash(a: usize, b: usize, c: usize) -> u32 {
    let mut s = (a as u32).wrapping_mul(0x9e37_79b9)
        ^ (b as u32).wrapping_mul(0x85eb_ca6b)
        ^ (c as u32).wrapping_mul(0xc2b2_ae35);
    s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d);
    s ^ (s >> 13)
}

fn clip(w: usize, h: usize, luma: impl Fn(usize, usize, usize) -> u8) -> Vec<Vec<u8>> {
    let frame = |t: usize| {
        let mut f: Vec<u8> = (0..w * h).map(|i| luma(i % w, i / w, t)).collect();
        f.resize(w * h + 2 * w.div_ceil(2) * h.div_ceil(2), 128);
        f
    };
    (0..FRAMES).map(frame).collect()
}

/// Soft texture that moves 3 samples a frame under fresh noise, which averaging two
/// references halves.
fn camera(w: usize, h: usize) -> Vec<Vec<u8>> {
    noisy_camera(w, h, 13)
}

fn noisy_camera(w: usize, h: usize, noise: usize) -> Vec<Vec<u8>> {
    clip(w, h, |x, y, t| {
        let (x3, wave) = (x + 3 * t, |p: usize, n: usize| (p % n).abs_diff(n / 2) * 160 / n);
        (60 + wave(x3 + y / 2, 46) + wave(y + x3 / 3, 34) + hash(x, y, t) as usize % noise) as u8
    })
}

/// Dots in lines on white, 11 rows further up in every frame.
fn scrolling(w: usize, h: usize) -> Vec<Vec<u8>> {
    clip(w, h, |x, y, t| {
        let row = y + 11 * t;
        if row % 24 < 14 && hash(x / 2, row / 2, 0) >> 30 == 0 {
            24
        } else {
            235
        }
    })
}

fn encode(size: (usize, usize), bframes: u8, frames: &[Vec<u8>]) -> Encoded {
    encode_as(Preset::Medium, size, bframes, frames)
}

fn encode_as(preset: Preset, (w, h): (usize, usize), bframes: u8, frames: &[Vec<u8>]) -> Encoded {
    let size = FrameSize {
        width: w as u32,
        height: h as u32,
    };
    let mut p = Params::from_preset(preset, size, FPS, RateControl::Cqp { qp: 30 });
    p.bframes = bframes;
    run::encode(p, frames).expect("encodes")
}

fn b_pictures(e: &Encoded) -> usize {
    e.frames.iter().filter(|f| f.0 == FrameKind::B).count()
}

#[test]
fn content_decides_and_the_streams_decode() {
    let bin = ffmpeg();
    for (size, bframes) in [((320, 240), 1), ((318, 242), 1), ((322, 250), 3)] {
        let e = encode(size, bframes, &camera(size.0, size.1));
        verify(&format!("camera {size:?}"), &e, size.0, size.1, bin.as_ref());
        println!("camera {size:?} of {bframes}: {} B", b_pictures(&e));
        assert!(b_pictures(&e) >= (FRAMES - 1) / 2, "camera {size:?}: {:?}", e.frames);

        let e = encode(size, bframes, &scrolling(size.0, size.1));
        verify(&format!("text {size:?}"), &e, size.0, size.1, bin.as_ref());
        assert_eq!(b_pictures(&e), 0, "text {size:?}: {:?}", e.frames);
    }
}

/// Between anchors that predict them well B pictures follow each other; where the noise leaves
/// much of what intra costs, there is one at a time.
#[test]
fn several_b_pictures_only_where_prediction_is_good() {
    let longest = |noise| {
        let e = encode((320, 240), 3, &noisy_camera(320, 240, noise));
        let runs = e.frames.split(|f| f.0 != FrameKind::B).map(<[_]>::len);
        runs.max().expect("a run")
    };
    assert_eq!((longest(4), longest(44)), (3, 1));
}

/// superfast and veryfast do not weigh costs: every picture that did not scroll is between two
/// anchors, also where the noise makes medium code P pictures.
#[test]
fn the_fast_rows_only_look_for_scrolls() {
    let (size, bin) = ((320, 240), ffmpeg());
    let noisy = noisy_camera(size.0, size.1, 120);
    assert!(
        b_pictures(&encode(size, 1, &noisy)) < (FRAMES - 1) / 2,
        "medium weighs the cost"
    );
    for preset in [Preset::Superfast, Preset::Veryfast] {
        let e = encode_as(preset, size, 1, &noisy);
        verify(&format!("{preset:?} camera"), &e, size.0, size.1, bin.as_ref());
        assert_eq!(b_pictures(&e), (FRAMES - 1) / 2, "{preset:?}: {:?}", e.frames);
        let e = encode_as(preset, size, 1, &scrolling(size.0, size.1));
        verify(&format!("{preset:?} text"), &e, size.0, size.1, bin.as_ref());
        assert_eq!(b_pictures(&e), 0, "{preset:?} text: {:?}", e.frames);
    }
}

/// ultrafast, whose number of B pictures is fixed, still codes none across a scroll: the frame
/// before a scrolled one is an anchor, and so is the scrolled one.
#[test]
fn a_fixed_pattern_stops_at_a_scroll() {
    let (size, bin) = ((320, 240), ffmpeg());
    let e = encode_as(Preset::Ultrafast, size, 1, &camera(size.0, size.1));
    assert_eq!(b_pictures(&e), (FRAMES - 1) / 2, "camera: {:?}", e.frames);
    let e = encode_as(Preset::Ultrafast, size, 1, &scrolling(size.0, size.1));
    verify("ultrafast text", &e, size.0, size.1, bin.as_ref());
    assert_eq!(b_pictures(&e), 0, "text: {:?}", e.frames);
    let mut frames = camera(size.0, size.1);
    frames.extend(scrolling(size.0, size.1));
    let e = encode_as(Preset::Ultrafast, size, 1, &frames);
    verify("ultrafast camera, then text", &e, size.0, size.1, bin.as_ref());
    assert_eq!(
        (b_pictures(&e), e.frames.len()),
        ((FRAMES - 1) / 2, 2 * FRAMES),
        "{:?}",
        e.frames
    );
}

/// The frame before a cut, and the last one, are anchors; every frame is coded once.
#[test]
fn a_cut_ends_the_mini_gop() {
    let (w, h) = (320, 240);
    let mut frames = camera(w, h);
    frames.extend(scrolling(w, h));
    let e = encode((w, h), 2, &frames);
    verify("cut", &e, w, h, ffmpeg().as_ref());
    assert_eq!(e.frames.len(), frames.len());
    let intra: Vec<usize> = (0..e.frames.len())
        .filter(|&i| matches!(e.frames[i].0, FrameKind::Idr | FrameKind::I))
        .collect();
    assert_eq!(
        intra,
        [0, FRAMES],
        "coding order: nothing of the first shot follows the cut"
    );
}

#[test]
fn every_thread_count_gives_the_same_stream() {
    let bin = ffmpeg();
    let size = (640, 354);
    let mut frames = camera(size.0, size.1);
    frames.extend(scrolling(size.0, size.1));
    for (preset, bframes) in [(Preset::Medium, None), (Preset::Slow, Some(3)), (Preset::Slower, None)] {
        let mut s = Settings::new(preset, TuneSet::NONE, FPS, true);
        (s.crf, s.bframes) = (Some(26.0), bframes);
        let what = format!("{preset:?} with {bframes:?} B pictures");
        assert_invariant(&what, &s, (size.0 as u32, size.1 as u32), &frames, bin.as_ref());
    }
}
