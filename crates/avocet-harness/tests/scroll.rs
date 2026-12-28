//! Scrolling text: the search reaches rows that moved further than its descent walks, in P and
//! B pictures and in every reference, and the streams decode to the reconstruction at every
//! thread count.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::encoder::FrameKind;
use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::run;
use common::decoders::{ffmpeg, verify};
use common::threads::assert_invariant;

const FPS: Fps = Fps { num: 25, den: 1 };
/// How far the page has moved in each frame: uneven steps either way, and one still frame.
const AT: [i32; 10] = [300, 317, 366, 366, 419, 460, 431, 398, 445, 498];

/// A page of glyph-like 2x2 dots on white, in lines with gaps, below a bar that stays.
fn frame(w: usize, h: usize, by: i32) -> Vec<u8> {
    let dot = |x: usize, y: i32| {
        let mut s = ((y >> 1) as u32).wrapping_mul(0x9e37_79b9) ^ ((x >> 1) as u32).wrapping_mul(0x85eb_ca6b);
        s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d);
        if y % 24 < 14 && s >> 30 == 0 { 24 } else { 235 }
    };
    let mut out: Vec<u8> = (0..w * h)
        .map(|i| {
            if i / w < 24 {
                90
            } else {
                dot(i % w, (i / w) as i32 + by)
            }
        })
        .collect();
    out.resize(w * h * 3 / 2, 128);
    out
}

fn page(w: usize, h: usize) -> Vec<Vec<u8>> {
    AT.iter().map(|&by| frame(w, h, by)).collect()
}

fn params(size: (usize, usize), bframes: u8, scroll: bool) -> Params {
    let size = FrameSize {
        width: size.0 as u32,
        height: size.1 as u32,
    };
    let mut p = Params::from_preset(Preset::Medium, size, FPS, RateControl::Cqp { qp: 28 });
    (p.bframes, p.scroll) = (bframes, scroll);
    p
}

/// Without the candidate the same clip needs more than twice the bits, so the rows it finds
/// are what makes the difference, in P pictures, across B pictures, and at odd sizes.
#[test]
fn scrolled_text_costs_half_the_bits_and_decodes() {
    let bin = ffmpeg();
    for (size, bframes) in [((320, 240), 0), ((320, 240), 2), ((318, 242), 0), ((322, 250), 1)] {
        let frames = page(size.0, size.1);
        let what = format!("{size:?} with {bframes} B pictures");
        let on = run::encode(params(size, bframes, true), &frames).expect("encodes");
        let off = run::encode(params(size, bframes, false), &frames).expect("encodes");
        verify(&what, &on, size.0, size.1, bin.as_ref());
        let intra = |k: &(FrameKind, u8)| matches!(k.0, FrameKind::Idr | FrameKind::I);
        assert_eq!(
            on.frames.iter().filter(|k| intra(k)).count(),
            1,
            "{what}: a scroll is no cut"
        );
        println!("{what}: {} bytes, {} without", on.stream.len(), off.stream.len());
        assert!(2 * on.stream.len() < off.stream.len(), "{what}");
    }
}

#[test]
fn every_thread_count_gives_the_same_stream() {
    let bin = ffmpeg();
    let size = (640, 352);
    let frames = page(size.0, size.1);
    for (preset, bframes) in [(Preset::Medium, 0), (Preset::Slower, 2)] {
        let mut s = Settings::new(preset, TuneSet::NONE, FPS, true);
        (s.crf, s.bframes) = (Some(26.0), Some(bframes));
        let what = format!("scroll {preset:?} with {bframes} B pictures");
        assert_invariant(&what, &s, (size.0 as u32, size.1 as u32), &frames, bin.as_ref());
    }
}
