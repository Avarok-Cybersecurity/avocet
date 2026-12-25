//! Design 23b.3 step 4: the neighbour window (one context entry per column, the left struct,
//! sentinels for what is absent) gives the analysis (`Neighbours`' modes, `MotionNb` of each
//! list) and the slice coder (`SyntaxCtx`) exactly what the derivation from the decision
//! records gives (tests/common/gather.rs), for every macroblock of every picture coded at
//! sizes of the conformance matrix (its small ones and 1280x720) with both slice counts,
//! I, P and B pictures, both entropy coders and the intra and partition settings.

mod common;

use avocet_core::analysis::window::{CtxEntry, EntryKind};
use avocet_core::analysis::{InterPred, LumaMode, MbCtx, MbDecision, MbEntries, Neighbours};
use avocet_core::encoder::{
    CodedSlice, CoreEncoder, Output, PictureJob, Recon, Schedule, Sequential, SliceSpan, blank_decision,
};
use avocet_core::entropy::{MbSummary, SliceKind, SyntaxCtx};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::input::{PlaneRef, SourceFrame};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::{Mv, Partition};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Fps, FrameSize, Geometry, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, LowRes, frame_cost};
use common::gather;
use std::num::NonZeroU16;

/// Each picture's geometry, slices and records, as `Sequential` coded them.
#[derive(Default)]
struct Recorder(Vec<(Geometry, Vec<SliceSpan>, Vec<MbDecision>)>);

impl Schedule for Recorder {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, decisions: &mut [MbDecision]) -> Vec<CodedSlice> {
        let coded = Sequential.code(job, recon, decisions);
        self.0
            .push((*job.geometry(), job.slices().to_vec(), decisions.to_vec()));
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>) {
        Sequential.half_planes(r, scratch);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        frame_cost(cur, prev, k)
    }
}

/// Moving blocks over a gradient, with a patch of noise: skips, vectors, intra.
fn frame(w: usize, h: usize, t: usize) -> [Vec<u8>; 3] {
    let px = |x: usize, y: usize| {
        let noise = (x * 7919 + y * 104_729 + t * 31) % 97;
        let block = ((x + 3 * t) / 6 + (y + t) / 5) % 3 * 50;
        (if x < w / 3 && y > h / 2 { noise * 2 } else { block + y }) as u8
    };
    let y = (0..w * h).map(|i| px(i % w, i / w)).collect();
    let c = |o: usize| {
        (0..w * h / 4)
            .map(|i| px(2 * (i % (w / 2)) + o, 2 * (i / (w / 2))) / 2 + 30)
            .collect()
    };
    [y, c(1), c(5)]
}

fn record(p: Params) -> Vec<(Geometry, Vec<SliceSpan>, Vec<MbDecision>)> {
    let (w, h) = (p.size.width as usize, p.size.height as usize);
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let mut enc = CoreEncoder::new(p, kernels, Recon::References).expect("valid");
    let geo = *enc.geometry();
    let mut rec = Recorder::default();
    for t in 0..7 {
        let [y, cb, cr] = frame(w, h, t);
        let planes = [
            PlaneRef { stride: w, data: &y },
            PlaneRef {
                stride: w / 2,
                data: &cb,
            },
            PlaneRef {
                stride: w / 2,
                data: &cr,
            },
        ];
        let src = SourceFrame::from_i420(&geo, planes).expect("planes");
        enc.push_with(src, &mut rec, &mut |_: Output<'_>| {});
    }
    enc.flush_with(&mut rec, &mut |_: Output<'_>| {});
    rec.0
}

/// The slice kind the records imply (only whether it is a B slice matters to the context).
fn slice_kind(decisions: &[MbDecision]) -> SliceKind {
    let b = |d: &MbDecision| matches!(d.luma_mode, LumaMode::BDirect { .. } | LumaMode::BInter(_));
    let p = |d: &MbDecision| matches!(d.luma_mode, LumaMode::PSkip { .. } | LumaMode::Inter(_));
    match (decisions.iter().any(b), decisions.iter().any(p)) {
        (true, _) => SliceKind::B { l0: 1, l1: 1 },
        (false, true) => SliceKind::P { num_ref_idx_active: 1 },
        (false, false) => SliceKind::I,
    }
}

/// Compares the window with the records for every macroblock of one picture, walked in
/// address order across its slices with one context row (as the frame-thread and wavefront
/// drivers walk it; the others start a row per slice); returns the number compared.
fn compare(geo: &Geometry, spans: &[SliceSpan], ds: &[MbDecision], label: &str) -> usize {
    let (blank, kind) = (Picture::new(geo), slice_kind(ds));
    let ctx = |addr: usize| {
        let si = spans.iter().rposition(|s| s.first_mb <= addr).expect("a slice");
        MbCtx::new(geo, addr, spans[si].first_mb, si, 26)
    };
    gather::walk(ds, ctx, false, |i, c, win| {
        let before = &ds[..i];
        let nb = Neighbours::from_window(&blank, win, c);
        let at = format!("{label}: macroblock {}", c.addr);
        assert_eq!((nb.left_modes, nb.top_modes), gather::modes(before, c), "{at} modes");
        for l in 0..2 {
            assert_eq!(
                MotionNb::from_window(win, l),
                gather::motion(before, c, l),
                "{at} list {l}"
            );
        }
    });
    gather::walk(ds, ctx, true, |i, c, win| {
        let (cur, at) = (&ds[i], format!("{label}: macroblock {}", c.addr));
        let got = SyntaxCtx::from_window(kind, win, cur, &MbSummary::of(cur));
        assert_eq!(got, gather::syntax(kind, &ds[..i], cur, c), "{at} syntax");
    });
    ds.len()
}

#[test]
fn window_gives_what_the_records_give() {
    let (mut mbs, mut kinds) = (0, [0usize; 3]);
    for (k, &(w, h)) in [(16u32, 16u32), (176, 144), (18, 34), (64, 48), (1280, 720)]
        .iter()
        .enumerate()
    {
        for (pi, preset) in [Preset::Ultrafast, Preset::Superfast, Preset::Veryfast]
            .into_iter()
            .enumerate()
        {
            for (bframes, slices) in [(0u8, 1u16), (2, 4), (2, 1), (0, 4)] {
                let size = FrameSize { width: w, height: h };
                let mut p = Params::from_preset(preset, size, Fps { num: 25, den: 1 }, RateControl::Cqp { qp: 30 });
                p.bframes = bframes;
                p.slices = NonZeroU16::new(slices.min(h.div_ceil(16) as u16)).expect("slices");
                p.intra4x4 = (k + pi) % 3 != 2;
                p.intra8x8 = p.transform8x8 && (k + pi) % 2 == 0;
                for (pic, (geo, spans, ds)) in record(p).iter().enumerate() {
                    let label = format!("{w}x{h} {preset:?} b{bframes} s{slices} picture {pic}");
                    mbs += compare(geo, spans, ds, &label);
                    kinds[match slice_kind(ds) {
                        SliceKind::I => 0,
                        SliceKind::P { .. } => 1,
                        SliceKind::B { .. } => 2,
                    }] += 1;
                }
            }
        }
    }
    assert!(kinds.iter().all(|&n| n >= 20), "pictures by kind (I, P, B): {kinds:?}");
    assert!(mbs > 300_000, "{mbs} macroblocks compared");
}

#[test]
fn entries_survive_the_edge_words() {
    let mut d = blank_decision();
    d.luma_mode = LumaMode::Inter(InterPred {
        part: Partition::P8x8,
        ref_idx: [0, 1, 2, 3],
        mv: [Mv::new(1, 2), Mv::new(3, 4), Mv::new(5, -6), Mv::new(-300, 77)],
        mvd: [Mv::ZERO, Mv::ZERO, Mv::new(-7, 400), Mv::new(8, -9)],
    });
    let mut e = MbEntries::of(&d).bottom;
    assert_eq!((e.ref_idx[0], e.mvd[0]), ([2, 3], [[7, 255], [8, 9]]));
    e.luma = [1, 2, 3, 4];
    e.reserved = [9, 8, 7, 6];
    assert_eq!(CtxEntry::from_words(&e.to_words()), e);
    assert_eq!(CtxEntry::from_words(&CtxEntry::SENTINEL.to_words()), CtxEntry::SENTINEL);
    assert_eq!(e.mv[0][1], Mv::new(-300, 77));
    assert_eq!(e.kind, EntryKind::P8x8);
}
