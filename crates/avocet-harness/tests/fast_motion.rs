//! Motion far beyond what the search walks from a zero vector: the lookahead finds it from
//! halved pictures and hands its vectors to the search, so a fast pan costs little more than a
//! slow one, and the streams decode to the reconstruction at every thread count.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::run::{self, Encoded};
use common::decoders::{ffmpeg, verify};
use common::threads::assert_invariant;

const FPS: Fps = Fps { num: 25, den: 1 };
const FRAMES: i32 = 9;

fn hash(x: i32, y: i32) -> i32 {
    let mut s = (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
    s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d);
    ((s ^ (s >> 13)) & 0xff) as i32
}

/// Value noise whose cells are `1 << shift` samples wide, interpolated between their corners.
fn noise(x: i32, y: i32, shift: i32) -> i32 {
    let (cx, cy, one) = (x >> shift, y >> shift, 1 << shift);
    let (fx, fy) = (x & (one - 1), y & (one - 1));
    let row = |cy| hash(cx, cy) * (one - fx) + hash(cx + 1, cy) * fx;
    (row(cy) * (one - fy) + row(cy + 1) * fy) >> (2 * shift)
}

/// Texture of three scales, seen by a camera that jumps by `step` samples and back.
fn shaken(w: usize, h: usize, step: (i32, i32)) -> Vec<Vec<u8>> {
    let luma = |i: usize, t: i32| {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        // 0, 1, 2, 1, 0, ... steps from the start.
        let at = 2 - (t % 4 - 2).abs();
        let (x, y) = (x + at * step.0, y + at * step.1);
        ((4 * noise(x, y, 6) + 3 * noise(x, y, 4) + noise(x, y, 1)) / 8) as u8
    };
    let frame = |t: i32| {
        let mut f: Vec<u8> = (0..w * h).map(|i| luma(i, t)).collect();
        f.resize(w * h + 2 * w.div_ceil(2) * h.div_ceil(2), 128);
        f
    };
    (0..FRAMES).map(frame).collect()
}

fn encode((w, h): (usize, usize), bframes: u8, frames: &[Vec<u8>]) -> Encoded {
    let size = FrameSize {
        width: w as u32,
        height: h as u32,
    };
    let mut p = Params::from_preset(Preset::Medium, size, FPS, RateControl::Cqp { qp: 28 });
    p.bframes = bframes;
    run::encode(p, frames).expect("encodes")
}

#[test]
fn a_fast_pan_costs_little_more_than_a_slow_one() {
    let bin = ffmpeg();
    for (size, bframes) in [((1280, 720), 1), ((1278, 718), 1), ((1282, 722), 3)] {
        let slow = encode(size, bframes, &shaken(size.0, size.1, (6, 2)));
        let fast = encode(size, bframes, &shaken(size.0, size.1, (58, 28)));
        let what = format!("{size:?} with {bframes}");
        verify(&what, &fast, size.0, size.1, bin.as_ref());
        println!("{what}: {} bytes, {} slow", fast.stream.len(), slow.stream.len());
        assert!(2 * fast.stream.len() < 3 * slow.stream.len(), "{what}");
    }
}

#[test]
fn every_thread_count_gives_the_same_stream() {
    let bin = ffmpeg();
    let size = (640, 352);
    let frames = shaken(size.0, size.1, (58, 28));
    for preset in [Preset::Medium, Preset::Slower] {
        let s = Settings::new(preset, TuneSet::NONE, FPS, true);
        let what = format!("fast motion {preset:?}");
        assert_invariant(&what, &s, (size.0 as u32, size.1 as u32), &frames, bin.as_ref());
    }
}
