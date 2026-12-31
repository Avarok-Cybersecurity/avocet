//! Inter macroblocks with the 8x8 transform. A schedule of this test codes two in three inter
//! macroblocks again with it, in every macroblock kind, and FFmpeg and OpenH264 must decode the
//! streams to avocet's reconstruction. That proves the flag, both entropy coders beside 4x4 and
//! 8x8 neighbours, the levels, and the loop filter's edges and bS. Then superfast's own
//! decision, which chooses it, is decoded the same way.

mod common;

use avocet_core::analysis::MbRecord;
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, Sequential};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Deblock, Entropy, Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, LowRes};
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

/// Counts the inter macroblocks of each transform that the encoder's own decision chose.
#[derive(Default)]
struct Count {
    t8: usize,
    t4: usize,
}

impl Schedule for Count {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        let coded = Sequential.code(job, recon, records);
        for r in records.iter().filter(|r| !r.is_intra() && !r.is_skip() && r.coded != 0) {
            *if r.transform_8x8() { &mut self.t8 } else { &mut self.t4 } += 1;
        }
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>, k: &Kernels) {
        Sequential.half_planes(r, scratch, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        Sequential.frame_cost(cur, prev, k)
    }
}

/// superfast decides the transform of each inter macroblock: both occur, and FFmpeg decodes
/// the streams to the reconstruction.
#[test]
fn superfast_chooses_both_transforms_and_its_streams_decode() {
    let bin = ffmpeg();
    let frames = frames(9);
    for (entropy, qp) in ENTROPY.into_iter().flat_map(|e| [(e, 26), (e, 36)]) {
        let mut p = Params::from_preset(
            Preset::Superfast,
            FrameSize { width: W, height: H },
            FPS,
            RateControl::Cqp { qp },
        );
        p.entropy = entropy;
        assert!(p.inter8x8 && p.transform8x8, "superfast chooses");
        let mut count = Count::default();
        let enc = run::encode_with(p, &frames, &mut count).expect("encodes");
        let what = format!("superfast {entropy:?} qp {qp}");
        println!("{what}: {} with 8x8, {} with 4x4", count.t8, count.t4);
        assert!(
            count.t8 > 0 && count.t4 > 0,
            "{what}: {} with 8x8, {} with 4x4",
            count.t8,
            count.t4
        );
        verify(&what, &enc, W as usize, H as usize, bin.as_ref());
    }
}

/// ultrafast has no 8x8 transform; veryfast chooses it for inter macroblocks as superfast does.
#[test]
fn veryfast_chooses_the_transform_too() {
    let size = FrameSize { width: W, height: H };
    let p = Params::from_preset(Preset::Veryfast, size, FPS, RateControl::Cqp { qp: 26 });
    assert!(p.transform8x8 && p.inter8x8);
    let mut count = Count::default();
    run::encode_with(p, &frames(9), &mut count).expect("encodes");
    assert!(
        count.t4 > 0 && count.t8 > 0,
        "{} with 8x8, {} with 4x4",
        count.t8,
        count.t4
    );
}
