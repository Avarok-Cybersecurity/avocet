//! The levels `analysis::rd::trellis` chooses cost no more than any others it may choose, counted
//! here from the binarization itself, and the meter counts what the arithmetic coder writes.

use avocet_core::analysis::rd::rates::Rates;
use avocet_core::analysis::rd::trellis::{Costs, STEP, choose, may_have_level};
use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::binarize::{BinCtx, BinSink};
use avocet_core::entropy::cabac::meter::BIT;
use avocet_core::entropy::cabac::residual::{BlockCtxs, COEFF_ABS_LEVEL_MINUS1_8X8, flags8, residual_block};
use avocet_core::entropy::cabac::{BinCoder, Coder, InitSet, Meter};
use avocet_core::entropy::{Block, BlockCat};
use proptest::prelude::*;

/// Counts bins on contexts that stand still, as the trellis does.
struct Still<'a>(&'a Meter, u32);

impl BinSink for Still<'_> {
    fn bin(&mut self, ctx: BinCtx, val: bool) {
        self.1 += match ctx {
            BinCtx::Ctx(idx) => self.0.cost(idx, val),
            BinCtx::Bypass => BIT,
            BinCtx::Terminate => 0,
        };
    }

    fn bypass(&mut self, _bins: u32, n: u32) {
        self.1 += BIT * n;
    }
}

const LAMBDA: u32 = 549;

static IN_ORDER: [u8; 64] = {
    let mut order = [0; 64];
    let mut k = 0;
    while k < 64 {
        order[k] = k as u8;
        k += 1;
    }
    order
};

/// Distortion plus rate of `levels` for `mags`, in the trellis' unit.
fn cost<const N: usize>(
    meter: &Meter,
    cat: BlockCat,
    empty: u32,
    coded: u32,
    mags: &[u32; N],
    levels: &[u16; N],
) -> u64 {
    let d: u64 = mags
        .iter()
        .zip(levels)
        .map(|(&m, &l)| 16 * u64::from(m.abs_diff(u32::from(l) * STEP)).pow(2))
        .sum();
    let sig = (0..N).fold(0u64, |s, k| s | u64::from(levels[k] != 0) << k);
    if sig == 0 {
        return d + u64::from(LAMBDA) * u64::from(empty);
    }
    let level: [i16; N] = levels.map(|l| l as i16);
    let mut bins = Still(meter, 0);
    residual_block(
        &mut bins,
        cat,
        0,
        Block {
            levels: &level,
            order: &IN_ORDER[..N],
            sig,
        },
    );
    // The block's own flag, which `residual_block` codes for all but 8x8 blocks.
    let flag = if N == 64 { coded } else { 0 };
    d + u64::from(LAMBDA) * u64::from(bins.1 + flag)
}

fn check<const N: usize>(cat: BlockCat, qp: u8, mags: [u32; N], others: impl IntoIterator<Item = [u16; N]>) {
    let meter = Meter::new(InitSet::I, qp);
    let ctxs = (N < 64).then(|| BlockCtxs::of(cat));
    let (empty, coded) = ctxs.map_or((100, 300), |c| (meter.cost(c.coded, false), meter.cost(c.coded, true)));
    let c = Costs {
        rates: &Rates::of(
            &meter,
            |i| ctxs.map_or_else(|| flags8(i), |c| c.flags(i)),
            ctxs.map_or(COEFF_ABS_LEVEL_MINUS1_8X8, |c| c.abs),
        ),
        empty,
        coded,
        lambda: LAMBDA,
    };
    let may = (0..N).fold(0, |may, k| may | u64::from(may_have_level(mags[k])) << k);
    let mut out = [0; N];
    let chosen = choose(&c, |k| mags[k], may, 2063, &mut out);
    let levels: [u16; N] = core::array::from_fn(|k| if chosen.map >> k & 1 != 0 { out[k] } else { 0 });
    let total = |l: &[u16; N]| cost(&meter, cat, empty, coded, &mags, l);
    let (best, none) = (total(&levels), total(&[0; N]));
    assert_eq!(
        none - best,
        chosen.gain,
        "the gain over no levels: {levels:?} of {mags:?}"
    );
    for other in others {
        assert!(best <= total(&other), "{other:?} beats {levels:?} for {mags:?}");
    }
}

/// The three values a magnitude may be coded as.
fn tried(m: u32) -> [u16; 3] {
    let near = (m + STEP / 2) / STEP;
    [near, near.saturating_sub(1), 0].map(|l| l as u16)
}

proptest! {
    #[test]
    fn no_choice_of_four_levels_costs_less(qp in 0u8..=51, mags in proptest::array::uniform4(0u32..5 * STEP)) {
        let all = (0..81usize).map(|n| core::array::from_fn(|k| tried(mags[k])[n / 3usize.pow(k as u32) % 3]));
        check::<4>(BlockCat::ChromaDc { comp: 0 }, qp, mags, all);
    }

    #[test]
    fn no_random_choice_costs_less(
        qp in 0u8..=51,
        mags in proptest::collection::vec(prop_oneof![4 => 0u32..STEP, 2 => 0u32..4 * STEP, 1 => 0u32..40 * STEP], 64),
        picks in proptest::collection::vec(proptest::collection::vec(0usize..3, 64), 20),
    ) {
        let pick = |p: &Vec<usize>| -> [u16; 64] { core::array::from_fn(|k| tried(mags[k])[p[k]]) };
        let others = picks.iter().map(pick).chain([[0; 64], core::array::from_fn(|k| tried(mags[k])[0])]);
        check::<64>(BlockCat::Luma8x8, qp, mags.clone().try_into().expect("64"), others);
        let first: [u32; 16] = core::array::from_fn(|k| mags[k]);
        let others = picks.iter().map(|p| core::array::from_fn(|k| pick(p)[k]));
        check::<16>(BlockCat::Luma4x4, qp, first, others);
    }

    /// Bins of any skew: the meter's sum and the coder's bytes agree within 3 %.
    #[test]
    fn the_meter_counts_what_the_coder_writes(qp in 0u8..=51, seed in any::<u32>(), odds in 2u32..60) {
        let mut state = seed | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let bins: Vec<(u16, bool)> = (0..6000).map(|_| (60 + (next() >> 8) as u16 % 8, (next() >> 8).is_multiple_of(odds))).collect();
        let mut meter = Meter::new(InitSet::I, qp);
        let mut coder = Coder::new(BitWriter::new(), InitSet::I, qp);
        for &(ctx, bin) in &bins {
            meter.bin(BinCtx::Ctx(ctx), bin);
            coder.code(|out| out.bin(BinCtx::Ctx(ctx), bin));
        }
        coder.code(|out| out.bin(BinCtx::Terminate, true));
        let (counted, written) = (f64::from(meter.bits()) / f64::from(BIT), 8.0 * coder.finish().len() as f64);
        prop_assert!((counted - written).abs() < 0.03 * written + 24.0, "{counted} counted, {written} written");
    }
}

/// The meter's table is -log2 of the probabilities Table 9-44 is made from.
#[test]
fn costs_follow_the_probability_model() {
    let mut meter = Meter::new(InitSet::I, 26);
    // Context 60 is driven to every state by coding its more probable symbol.
    let mut seen = 0;
    for _ in 0..200 {
        let (a, b) = (meter.cost(60, false), meter.cost(60, true));
        let (mps, lps) = (a.min(b), a.max(b));
        let p = 2f64.powf(-f64::from(lps) / f64::from(BIT));
        assert!(
            (-(1.0 - p).log2() * f64::from(BIT) - f64::from(mps)).abs() < 1.5,
            "{mps} and {lps}"
        );
        seen = seen.max(lps);
        let more = a <= b;
        meter.bin(BinCtx::Ctx(60), !more);
    }
    assert!(
        (f64::from(seen) - (1.0 + 62.0 * 0.075_19) * f64::from(BIT)).abs() < 2.0,
        "{seen}"
    );
}
