//! Inter macroblocks with the 8x8 transform, which no preset's decision chooses yet: a schedule
//! of this test codes two in three inter macroblocks again with it, and FFmpeg and OpenH264
//! must decode the streams to avocet's reconstruction. That proves the flag, both entropy
//! coders beside 4x4 and 8x8 neighbours, the levels, and the loop filter's edges and bS.

mod common;

use avocet_core::params::{Deblock, Entropy, Fps, Params};
use avocet_harness::pattern::{Pattern, render};
use avocet_harness::run;
use common::content::Content;
use common::decoders::{ffmpeg, verify};
use common::matrix_p::{Cell, ENTROPY, keyint, params};
use common::recode::{Recode, Seen};

const FPS: Fps = Fps { num: 25, den: 1 };
const W: u32 = 176;
const H: u32 = 144;

fn cell(entropy: Entropy, qp: u8, deblock: Deblock, bframes: u8, slices: u16) -> Params {
    let mut p = params(
        &Cell {
            size: (W, H),
            qp,
            refs: 1,
            slices,
            deblock,
            keyint: keyint(250),
            partitions: true,
            content: Content::Synthetic(Pattern::Gradient),
            entropy,
        },
        FPS,
    );
    p.bframes = bframes;
    p.transform8x8 = true;
    p.intra8x8 = true;
    p.weighted_pred = false;
    p
}

/// Two patterns side by side in motion, with noise that changes every frame: residuals in
/// every macroblock kind.
fn frames(n: u32) -> Vec<Vec<u8>> {
    let mix = |t: u32| {
        let moving = render(Pattern::Checker { cell: 7 }, W, H, t);
        let (flat, noise) = (
            render(Pattern::Gradient, W, H, t),
            render(Pattern::Noise { seed: 3 }, W, H, t),
        );
        // The left quarter of each plane never changes: skipped macroblocks beside the others.
        let still = render(Pattern::Gradient, W, H, 0);
        let luma = (W * H) as usize;
        let texel = |i: usize| {
            let (at, width) = if i < luma {
                (i, W as usize)
            } else {
                (i - luma, W as usize / 2)
            };
            if at % width < width / 4 {
                return still[i];
            }
            let base = if (i / 24).is_multiple_of(2) { moving[i] } else { flat[i] };
            (u16::from(base) * 7 / 8 + u16::from(noise[i]) / 8) as u8
        };
        (0..flat.len()).map(texel).collect()
    };
    (0..n).map(mix).collect()
}

#[test]
fn streams_with_inter_8x8_blocks_decode_to_the_reconstruction() {
    let bin = ffmpeg();
    let frames = frames(9);
    let (on, off) = (Deblock::On { alpha: 0, beta: 0 }, Deblock::Off);
    let mut all = Seen::default();
    for entropy in ENTROPY {
        for (qp, deblock, bframes, slices) in [
            (18, on, 0, 1),
            (30, on, 0, 2),
            (30, off, 0, 1),
            (38, on, 0, 1),
            (18, on, 2, 1),
            (30, on, 3, 2),
            (30, off, 2, 1),
        ] {
            let mut sched = Recode::new();
            let p = cell(entropy, qp, deblock, bframes, slices);
            let enc = run::encode_with(p, &frames, &mut sched).expect("encodes");
            let what = format!("{entropy:?} qp {qp} {deblock:?} bframes {bframes} slices {slices}");
            let s = sched.seen;
            println!("{what}: {s:?}");
            assert!(s.p16x16 + s.p_parts > 0, "{what}: no 8x8 block in a P macroblock");
            verify(&what, &enc, W as usize, H as usize, bin.as_ref());
            all.p16x16 += s.p16x16;
            all.p_parts += s.p_parts;
            all.b += s.b;
            all.direct += s.direct;
            all.skips += s.skips;
        }
    }
    assert!(
        all.p16x16 > 0 && all.p_parts > 0 && all.b > 0 && all.direct > 0 && all.skips > 0,
        "{all:?}"
    );
}
