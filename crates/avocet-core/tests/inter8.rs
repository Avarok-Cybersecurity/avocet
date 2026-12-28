//! The 8x8 transform of inter macroblocks: which may use it, and that the flag is set only by
//! luma levels. That whole streams with it decode is `avocet-harness`'s `inter_transform8`.

use avocet_core::analysis::{AnalysisParams, BPred, InterPred, LumaMode, MbPixels, MbState, TransformSize, inter_code};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::inter::{BiMotion, Mv, Partition};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::Metric;
use avocet_core::transform::{dct8, scale};
use proptest::prelude::*;

fn params(transform_8x8_mode: bool, transform_bypass: bool) -> AnalysisParams {
    AnalysisParams {
        intra4x4: true,
        transform_8x8_mode,
        intra8x8: false,
        inter8x8: false,
        intra_nxn_inter: true,
        metric: Metric::Satd,
        rd: None,
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass,
        kernels: Kernels::new(Isa::from_env().expect("AVOCET_SIMD")),
    }
}

fn p(part: Partition) -> LumaMode {
    LumaMode::Inter(InterPred {
        part,
        ref_idx: [0; 4],
        mv: [Mv::ZERO; 4],
        mvd: [Mv::ZERO; 4],
    })
}

#[test]
fn only_coded_inter_macroblocks_of_a_lossy_8x8_picture_may_use_it() {
    let direct = |skip| LumaMode::BDirect {
        skip,
        motion: [BiMotion::INTRA; 4],
    };
    let b = LumaMode::BInter(BPred {
        motion: BiMotion::INTRA,
        mvd: [Mv::ZERO; 2],
    });
    use Partition::{P8x8, P8x16, P16x8, P16x16};
    let inter = [p(P16x16), p(P16x8), p(P8x16), p(P8x8), b, direct(false)];
    let others = [
        LumaMode::PSkip { mv: Mv::ZERO },
        LumaMode::I16x16 { mode: 0 },
        LumaMode::I4x4 { modes: [0; 16] },
        LumaMode::I8x8 { modes: [0; 4] },
    ];
    for m in &inter {
        assert!(TransformSize::may_be_8x8(m, &params(true, false)), "{m:?}");
        assert!(!TransformSize::may_be_8x8(m, &params(false, false)), "{m:?}, 8x8 off");
        assert!(!TransformSize::may_be_8x8(m, &params(true, true)), "{m:?}, lossless");
    }
    for m in &others {
        assert!(!TransformSize::may_be_8x8(m, &params(true, false)), "{m:?}");
    }
}

fn pixels(v: &[u8]) -> MbPixels {
    MbPixels {
        y: v[..256].try_into().unwrap(),
        cb: v[256..320].try_into().unwrap(),
        cr: v[320..].try_into().unwrap(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// The flag is set exactly when a luma level is, whatever the macroblock before left; and
    /// the samples are the prediction plus the inverse transform of the levels the map names.
    #[test]
    fn the_flag_follows_the_levels_and_the_samples_the_levels(
        pred in prop::collection::vec(any::<u8>(), 384),
        noise in prop::collection::vec((0usize..384, any::<i8>()), 0..60),
        amp in 0i8..40,
        qp in 1u8..=51,
        stale: bool,
    ) {
        let mut src = pred.clone();
        for (at, d) in noise {
            src[at] = src[at].saturating_add_signed(d % (amp + 1));
        }
        let (src, pred) = (pixels(&src), pixels(&pred));
        let mut mb = MbState::new();
        mb.head.inter_8x8 = stale;
        mb.recon = pred.clone();
        inter_code::code(&src, qp, 20, &params(true, false), TransformSize::T8x8, &mut mb);
        prop_assert_eq!(mb.head.inter_8x8, mb.head.cbp_luma() != 0);
        let levels = mb.levels.named(&mb.head.map, true);
        let (l, _) = levels.luma.as_flattened().as_chunks::<64>();
        for (b8, l) in l.iter().enumerate() {
            let r = dct8::inverse8x8(&scale::scale8x8(&l.map(i32::from), qp));
            for (k, r) in r.iter().enumerate() {
                let at = 16 * (8 * (b8 / 2) + k / 8) + 8 * (b8 % 2) + k % 8;
                prop_assert_eq!(i32::from(mb.recon.y[at]), (i32::from(pred.y[at]) + r).clamp(0, 255));
            }
        }
        // And with the 4x4 transform it is off.
        mb.head.inter_8x8 = stale;
        mb.recon = pred.clone();
        inter_code::code(&src, qp, 20, &params(true, false), TransformSize::T4x4, &mut mb);
        prop_assert!(!mb.head.inter_8x8);
    }
}
