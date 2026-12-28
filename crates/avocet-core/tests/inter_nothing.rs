//! `inter_code::codes_nothing`, the early-skip test, is exactly whether `inter_code::code`
//! would code no level: for residuals around the quantiser's dead zone, where both answers
//! occur, at every QP and with every available kernel set.

use avocet_core::analysis::{AnalysisParams, MbPixels, MbState, TransformSize, inter_code};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::kernels::{BlockMask, Isa, Kernels};
use avocet_core::params::Metric;
use avocet_core::transform::scan::scan;
use proptest::prelude::*;

fn params(k: Kernels) -> AnalysisParams {
    AnalysisParams {
        intra4x4: true,
        transform_8x8_mode: false,
        intra8x8: false,
        inter8x8: false,
        intra_nxn_inter: true,
        metric: Metric::Satd,
        rd: None,
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass: false,
        kernels: k,
    }
}

/// A prediction off by sparse noise of at most `amp`.
fn near(src: &[u8], noise: &[(u16, i8)], amp: i8) -> Vec<u8> {
    let mut out = src.to_vec();
    for &(at, d) in noise {
        let at = usize::from(at) % out.len();
        out[at] = out[at].saturating_add_signed(d % (amp + 1));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn codes_nothing_is_code_is_empty(
        y in proptest::collection::vec(any::<u8>(), 256),
        c in proptest::collection::vec(any::<u8>(), 128),
        noise in proptest::collection::vec((any::<u16>(), any::<i8>()), 0..40),
        amp in 0i8..24,
        qp in 0u8..=51,
        qpc in 0u8..=39,
    ) {
        let src = MbPixels { y: y.clone().try_into().unwrap(), cb: c[..64].try_into().unwrap(), cr: c[64..].try_into().unwrap() };
        let all: Vec<u8> = [&y[..], &c[..]].concat();
        let p = near(&all, &noise, amp);
        let pred = MbPixels { y: p[..256].try_into().unwrap(), cb: p[256..320].try_into().unwrap(), cr: p[320..].try_into().unwrap() };
        for isa in Isa::available() {
            let ap = params(Kernels::new(isa));
            let mut mb = MbState::new();
            let nothing = inter_code::codes_nothing(&src, &pred, qp, qpc, &ap, &mut mb.levels);
            mb.recon = pred.clone();
            inter_code::code(&src, qp, qpc, &ap, TransformSize::T4x4, &mut mb);
            prop_assert_eq!(
                nothing,
                mb.head.map.is_empty(),
                "{:?} qp {} qpc {}", isa, qp, qpc
            );
        }
    }
}

/// The coefficient cost of levels in coding order: a ±1 costs by the zeros before it, and
/// any larger level more than every limit.
fn block_cost(levels: &[i32]) -> u32 {
    const RUN_COST: [u32; 16] = [3, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    if levels.iter().any(|l| l.abs() > 1) {
        return 1 << 16;
    }
    let at: Vec<usize> = (0..levels.len()).filter(|&i| levels[i] != 0).collect();
    let runs = at.iter().scan(0, |next, &i| Some(i - core::mem::replace(next, i + 1)));
    runs.map(|run| RUN_COST[run]).sum()
}

/// Blocks with the given levels, and their mask with the entries before `from` left out.
fn blocks<const N: usize>(levels: &[(usize, i16)], from: usize) -> ([[i16; 16]; N], BlockMask) {
    let mut coef = [[0i16; 16]; N];
    for &(at, l) in levels {
        coef[at / 16 % N][at % 16] = l;
    }
    let bits = |least: i16| {
        let has = |b: &[i16; 16]| b[from..].iter().any(|l| l.abs() >= least);
        coef.iter().enumerate().fold(0, |m, (i, b)| m | u16::from(has(b)) << i)
    };
    let mask = BlockMask {
        nonzero: bits(1),
        beyond_one: bits(2),
    };
    (coef, mask)
}

fn few_levels() -> impl Strategy<Value = Vec<(usize, i16)>> {
    let level = prop_oneof![8 => Just(1i16), 8 => Just(-1), 1 => -3i16..=3];
    proptest::collection::vec((0usize..256, level), 0..10)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// A component's AC levels are kept when the costs of its four blocks (zig-zag order
    /// without the DC, which the kernel leaves in entry 0) sum to 4 or more.
    #[test]
    fn chroma_ac_is_kept_by_the_cost_sum(levels in few_levels()) {
        let (coef, mask) = blocks::<8>(&levels, 1);
        for c in 0..2 {
            let part = 4 * c..4 * c + 4;
            let cost: u32 = coef[part.clone()].iter().map(|b| block_cost(&scan(&b.map(i32::from))[1..])).sum();
            let coded = part.fold(0, |m, b| m | u16::from(coef[b][1..] != [0; 15]) << b);
            prop_assert_eq!(inter_code::chroma_ac_kept(&coef, mask, c), if cost < 4 { 0 } else { coded }, "{:?}", coef);
        }
    }

    /// A luma quadrant is kept when it costs 4 or more and all four cost 6 or more.
    #[test]
    fn luma_is_kept_by_the_cost_sums(levels in few_levels()) {
        let (coef, mask) = blocks::<16>(&levels, 0);
        let cost: Vec<u32> = coef
            .chunks(4)
            .map(|q| q.iter().map(|b| block_cost(&scan(&b.map(i32::from)))).sum())
            .collect();
        let kept = |b: usize| coef[b] != [0; 16] && cost[b / 4] >= 4 && cost.iter().sum::<u32>() >= 6;
        let want = (0..16).fold(0, |m, b| m | u16::from(kept(b)) << b);
        prop_assert_eq!(inter_code::luma_kept(&coef, mask), want, "{:?}", coef);
    }
}
