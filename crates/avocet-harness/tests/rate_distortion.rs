//! Decisions by rate and distortion (`Params::rd`): fewer bits at the same PSNR than decisions by
//! estimate, and streams that decode to the reconstruction at odd sizes, in every kind of
//! picture, from the finest quantiser to the coarsest, and at every thread count.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::encoder::FrameKind;
use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::run::{self, Encoded};
use common::decoders::{ffmpeg, verify};
use common::threads::assert_invariant;

const FPS: Fps = Fps { num: 25, den: 1 };
const FRAMES: usize = 7;

/// A textured background that moves, a flat field, and a disc that moves the other way.
fn scene(w: usize, h: usize) -> Vec<Vec<u8>> {
    let wave = |p: usize, n: usize| (p % n).abs_diff(n / 2) * 130 / n;
    let grain = |x: usize, y: usize, t: usize| (x * 7919 + y * 104_729 + t * 1_299_709) % 11;
    let luma = |x: usize, y: usize, t: usize| {
        let (dx, dy) = ((x + 5 * t).abs_diff(w / 2), y.abs_diff(h / 2));
        let v = if dx * dx + dy * dy < h * h / 16 {
            30 + wave(x + 5 * t + y, 7) + wave(y, 13)
        } else if y < h / 4 {
            150
        } else {
            40 + wave(x + 3 * t + y / 2, 46) + wave(y + x / 3, 17)
        };
        (v + grain(x, y, t)) as u8
    };
    let frame = |t: usize| {
        let mut f: Vec<u8> = (0..w * h).map(|i| luma(i % w, i / w, t)).collect();
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        f.extend((0..cw * ch).map(|i| (100 + wave(i % cw + 2 * t, 30) / 2) as u8));
        f.extend((0..cw * ch).map(|i| (90 + wave(i / cw, 22) / 2) as u8));
        f
    };
    (0..FRAMES).map(frame).collect()
}

fn encode((w, h): (usize, usize), qp: u8, rd: bool, frames: &[Vec<u8>]) -> Encoded {
    let size = FrameSize {
        width: w as u32,
        height: h as u32,
    };
    let mut p = Params::from_preset(Preset::Slower, size, FPS, RateControl::Cqp { qp });
    p.rd = p.rd.filter(|_| rd);
    run::encode(p, frames).expect("encodes")
}

#[test]
fn every_kind_of_picture_decodes_at_every_quantiser() {
    let bin = ffmpeg();
    for (size, qps) in [((176, 144), 1..=51), ((174, 146), 20..=24), ((18, 34), 25..=27)] {
        let frames = scene(size.0, size.1);
        for qp in qps {
            let e = encode(size, qp, true, &frames);
            verify(&format!("{size:?} at QP {qp}"), &e, size.0, size.1, bin.as_ref());
            assert!(e.frames.iter().any(|f| f.0 != FrameKind::Idr), "{size:?}");
        }
    }
}

/// Mean squared error of the luma, and the stream's bytes.
fn quality(e: &Encoded, frames: &[Vec<u8>], luma: usize) -> (f64, usize) {
    let sum: u64 = e
        .recon
        .chunks(frames[0].len())
        .zip(frames)
        .flat_map(|(r, s)| r[..luma].iter().zip(&s[..luma]))
        .map(|(&a, &b)| u64::from(a.abs_diff(b)).pow(2))
        .sum();
    (sum as f64 / (luma * frames.len()) as f64, e.stream.len())
}

/// Between two quantisers without, the point with rates lies well below the line.
#[test]
fn rates_save_bits_at_the_same_error() {
    let size = (320, 240);
    let frames = scene(size.0, size.1);
    let at = |qp, rd| quality(&encode(size, qp, rd, &frames), &frames, size.0 * size.1);
    for qp in [22, 28, 34] {
        let (error, bytes) = at(qp, true);
        let (fine, coarse) = (at(qp, false), at(qp + 4, false));
        let along = ((error / fine.0).ln() / (coarse.0 / fine.0).ln()).clamp(0.0, 1.0);
        let without = (fine.1 as f64).powf(1.0 - along) * (coarse.1 as f64).powf(along);
        println!("QP {qp}: {bytes} bytes, {without:.0} without at MSE {error:.1}");
        assert!((bytes as f64) < 0.93 * without, "QP {qp}");
    }
}

#[test]
fn every_thread_count_gives_the_same_stream() {
    let bin = ffmpeg();
    for size in [(640, 352), (426, 240)] {
        let frames = scene(size.0, size.1);
        for preset in [Preset::Slow, Preset::Slower] {
            let mut s = Settings::new(preset, TuneSet::NONE, FPS, true);
            s.crf = Some(24.0);
            let what = format!("rates {preset:?} {size:?}");
            assert_invariant(&what, &s, (size.0 as u32, size.1 as u32), &frames, bin.as_ref());
        }
    }
}
