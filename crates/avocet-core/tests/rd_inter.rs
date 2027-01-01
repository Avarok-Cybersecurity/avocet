//! Inter macroblocks decided by rate and distortion: one that quantises to nothing when
//! skipped is still compared with the motion that predicts it better, and moving the chosen
//! vectors by quarter samples only ever lowers the cost.

use avocet_core::analysis::rd::{Rd, RowRate, SliceRate};
use avocet_core::analysis::{
    AnalysisParams, BParams, InterParams, LumaMode, MbCtx, MbPixels, MbState, NbRow, Neighbours, analyse_b_mb,
    analyse_p_mb,
};
use avocet_core::entropy::SliceKind;
use avocet_core::entropy::cabac::InitSet;
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::entropy::mb_layer::MbLayerCfg;
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::weight::PredWeights;
use avocet_core::inter::{BlockMotion, Mv, MvLimits};
use avocet_core::kernels::Kernels;
use avocet_core::params::presets::lookup;
use avocet_core::params::{CabacInitIdc, Geometry, Metric, Preset, RateDistortion};

/// The macroblock analysed: the first of a slice, so no neighbour is available and P_Skip and
/// spatial direct predict without motion.
const ADDR: usize = 12;
const AT: usize = 32;

/// A wave of `amplitude` around grey with a little noise, moved right by `shift` samples.
fn wave(amplitude: f64, shift: f64, noise: u64) -> Picture {
    let mut pic = Picture::new(&Geometry::new(80, 80).expect("geometry"));
    let mut s = 0x9e37_79b9_7f4a_7c15u64 ^ noise;
    for y in 0..80 {
        for x in 0..80 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let v = ((x as f64 - shift) * 0.7).sin() + (y as f64 * 0.5).cos();
            pic.y
                .set(x, y, (128.0 + amplitude * v + (s % (noise + 1)) as f64) as u8);
        }
    }
    for y in 0..40 {
        for x in 0..40 {
            pic.cb.set(x, y, 128);
            pic.cr.set(x, y, 128);
        }
    }
    pic
}

fn source(pic: &Picture) -> MbPixels {
    let mut mb = MbPixels::ZERO;
    for (i, y) in mb.y.iter_mut().enumerate() {
        *y = pic.y.at(AT + i % 16, AT + i / 16);
    }
    (mb.cb, mb.cr) = ([128; 64], [128; 64]);
    mb
}

/// The macroblock of `src` predicted from `refs` (one: a P picture; two: a B picture's lists),
/// and its cost, decided by `search` at `qp`.
fn decide(src: &Picture, refs: &[&RefPicture], qp: u8, search: RateDistortion) -> (LumaMode, u64) {
    let (mode, cost, _) = decided(src, refs, qp, search);
    (mode, cost)
}

/// `decide`, and whether the decision left the row's contexts past the macroblock
/// (`MbState::metered`); where it did, they are what metering the macroblock again gives.
fn decided(src: &Picture, refs: &[&RefPicture], qp: u8, search: RateDistortion) -> (LumaMode, u64, bool) {
    let geo = Geometry::new(80, 80).expect("geometry");
    let ctx = MbCtx::new(&geo, ADDR, ADDR, 0, qp);
    let mut above = NbRow::new(geo.mb_width());
    let win = above.window(&ctx);
    let kind = match refs.len() {
        1 => SliceKind::P { num_ref_idx_active: 1 },
        _ => SliceKind::B { l0: 1, l1: 1 },
    };
    let row = RowRate::new(SliceRate {
        kind,
        set: InitSet::of(kind, CabacInitIdc::Idc0),
        qp,
        cfg: MbLayerCfg {
            transform_8x8_mode: true,
        },
    });
    let kernels = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let rd = Rd {
        win: &win,
        row: &row,
        search,
        isa: kernels.isa(),
    };
    let ap = AnalysisParams {
        intra4x4: true,
        transform_8x8_mode: true,
        intra8x8: true,
        inter8x8: true,
        intra_nxn_inter: true,
        metric: Metric::Satd,
        rd: Some(search),
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass: false,
        kernels,
    };
    let list = |refs| InterParams {
        refs,
        search: refs,
        weights: PredWeights::NONE,
        motion: lookup(Preset::Slower).motion,
        scroll: &[],
        near: &[],
        limits: MvLimits {
            x: (-8192, 8191),
            y: (-2048, 2047),
        },
    };
    let (mb, mut out) = (source(src), MbState::new());
    let edges = || Neighbours::from_window(src, &win, &ctx);
    let nb = MotionNb::from_window(&win, 0);
    match refs {
        [_] => analyse_p_mb(&ctx, edges, &nb, &mb, &list(refs), &ap, Some(&rd), &mut out),
        _ => {
            let col = [[BlockMotion {
                ref_idx: 0,
                mv: Mv::ZERO,
            }; 4]; 25];
            let bp = BParams {
                l0: list(&refs[..1]),
                l1: list(&refs[1..]),
                col: &col,
            };
            analyse_b_mb(&ctx, edges, [&nb, &nb], &mb, &bp, &ap, Some(&rd), &mut out);
        }
    }
    let after = out.metered.take();
    let left = after.is_some();
    let (mut taken, mut again) = (row.clone(), row.clone());
    taken.pass(after, &win, &out);
    again.pass(None, &win, &out);
    assert_eq!(format!("{taken:?}"), format!("{again:?}"), "{:?}", out.head.luma_mode);
    (out.head.luma_mode, rd.cost(&mb, &out), left)
}

fn slower() -> RateDistortion {
    lookup(Preset::Slower)
        .rd
        .expect("slower decides by rate and distortion")
}

#[test]
fn a_still_looking_macroblock_that_moved_is_not_skipped() {
    let eager = RateDistortion {
        still_bits: None,
        still_refined: true,
        ..slower()
    };
    let (here, moved) = (wave(12.0, 0.0, 0), wave(12.0, 1.0, 0));
    let r = RefPicture::new(&here, 0, 0);
    for refs in [&[&r][..], &[&r, &r]] {
        let (mode, cost) = decide(&moved, refs, 38, eager);
        let skipped = matches!(mode, LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. });
        assert!(skipped, "it quantises to nothing: {mode:?}");
        let (mode, less) = decide(&moved, refs, 38, slower());
        assert!(matches!(mode, LumaMode::Inter(_) | LumaMode::BInter(_)), "{mode:?}");
        assert!(less < cost, "{less} against {cost}");
        let (mode, _) = decide(&here, refs, 38, slower());
        let skipped = matches!(mode, LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. });
        assert!(skipped, "it did not move: {mode:?}");
    }
}

/// A macroblock whose candidates were coded whole is not metered once more to move the row's
/// contexts past it: the trial that won left them (`decided` compares the two).
#[test]
fn the_winning_trial_leaves_the_rows_contexts() {
    let r = RefPicture::new(&wave(40.0, 0.0, 20), 0, 0);
    for lists in [1, 2] {
        let refs = [&r, &r];
        let left = (0..24u8)
            .filter(|&i| {
                decided(
                    &wave(40.0, 0.13 * f64::from(i), 24),
                    &refs[..lists],
                    24 + i % 12,
                    slower(),
                )
                .2
            })
            .count();
        assert!(left >= 20, "{lists} lists: {left} of 24");
    }
}

#[test]
fn moving_the_vectors_never_costs_more_and_often_less() {
    let still = RateDistortion {
        vectors: false,
        ..slower()
    };
    for lists in [1, 2] {
        let mut less = 0;
        for i in 0..60 {
            let r = RefPicture::new(&wave(40.0, 0.0, 20), 0, 0);
            let src = wave(40.0, 0.13 * f64::from(i), 24);
            let refs = [&r, &r];
            let (_, without) = decide(&src, &refs[..lists], 24 + (i % 12) as u8, still);
            let (_, with) = decide(&src, &refs[..lists], 24 + (i % 12) as u8, slower());
            assert!(with <= without, "{lists} lists, {i}: {with} against {without}");
            less += u32::from(with < without);
        }
        assert!(less >= 10, "{lists} lists: {less} of 60 cost less");
    }
}

/// veryfast codes a candidate with the transform the estimate chooses instead of with both:
/// for the same wherever the estimate was right, and over many macroblocks for more. (One
/// macroblock may cost less: the candidates after the first take the transform of the cheapest
/// so far.)
#[test]
fn one_transform_costs_the_same_often_and_more_overall() {
    let one = RateDistortion {
        one_transform: true,
        ..slower()
    };
    assert!(!slower().one_transform, "slower compares both transforms");
    let (mut same, mut both_sum, mut single_sum) = (0, 0u64, 0u64);
    for i in 0..60 {
        let r = RefPicture::new(&wave(40.0, 0.0, 20), 0, 0);
        let src = wave(40.0, 0.13 * f64::from(i), 24 + 4 * (i as u64 % 5));
        let (_, both) = decide(&src, &[&r], 24 + (i % 12) as u8, slower());
        let (_, single) = decide(&src, &[&r], 24 + (i % 12) as u8, one);
        same += u32::from(both == single);
        both_sum += both >> 10;
        single_sum += single >> 10;
    }
    assert!((20..60).contains(&same), "{same} of 60 cost the same");
    assert!(both_sum < single_sum, "{both_sum} against {single_sum}");
}
