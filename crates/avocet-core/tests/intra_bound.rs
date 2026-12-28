//! Intra_4x4 and Intra_8x8 stop as soon as their running cost reaches a limit: the limit
//! only ever cuts a search whose result could not be chosen, so the decision of every
//! macroblock is the one the full searches give (byte-identical streams).

use avocet_core::analysis::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, lambda};
use avocet_core::analysis::{
    AnalysisParams, Avail, LumaMode, MbCtx, MbPixels, MbState, Neighbours, analyse_mb, luma4, luma8, luma16,
    search_limit,
};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::intra::modes::ModeNb;
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::Metric;
use proptest::prelude::*;

fn mode_nb() -> impl Strategy<Value = ModeNb> {
    prop_oneof![
        Just(ModeNb::UNAVAILABLE),
        Just(ModeNb::NOT_INTRA4X4),
        (0u8..9).prop_map(ModeNb::mode)
    ]
}

/// Smooth or noisy samples: smooth content makes Intra_16x16 win, noise the small blocks.
fn samples<const N: usize>() -> impl Strategy<Value = [u8; N]> {
    (any::<u8>(), 0u8..=255, proptest::collection::vec(any::<u8>(), N)).prop_map(|(base, amp, noise)| {
        core::array::from_fn(|i| base.wrapping_add(((u16::from(noise[i]) * u16::from(amp)) >> 8) as u8))
    })
}

prop_compose! {
    fn neighbours()(
        qp in 10u8..=51,
        flags in any::<[bool; 4]>(),
        top in samples::<24>(),
        left in samples::<16>(),
        corner in any::<u8>(),
        left_modes in [mode_nb(), mode_nb(), mode_nb(), mode_nb()],
        top_modes in [mode_nb(), mode_nb(), mode_nb(), mode_nb()],
    ) -> Neighbours {
        let avail = Avail { a: flags[0], b: flags[1], c: flags[1] && flags[2], d: flags[0] && flags[1] && flags[3] };
        let unavail = |n: ModeNb, on: bool| if on { n } else { ModeNb::UNAVAILABLE };
        Neighbours {
            ctx: MbCtx { addr: 0, mb_x: 1, mb_y: 1, mb_width: 3, qp, slice: 0, avail },
            top,
            left,
            corner,
            top_c: [[128; 8]; 2],
            left_c: [[128; 8]; 2],
            corner_c: [128; 2],
            left_modes: left_modes.map(|n| unavail(n, avail.a)),
            top_modes: top_modes.map(|n| unavail(n, avail.b)),
        }
    }
}

/// The kernels of every ISA this CPU supports.
fn kernels() -> Vec<Kernels> {
    Isa::available().into_iter().map(Kernels::new).collect()
}

fn params(k: Kernels, intra8x8: bool) -> AnalysisParams {
    AnalysisParams {
        intra4x4: true,
        transform_8x8_mode: intra8x8,
        intra8x8,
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn intra4x4_limit_cuts_exactly_at_the_full_cost(nb in neighbours(), src in samples::<256>()) {
        for k in kernels() {
            let lam = lambda(nb.ctx.qp);
            let full = luma4::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, u32::MAX).expect("no limit");
            prop_assert!(luma4::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, full.cost).is_none());
            let kept = luma4::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, full.cost + 1).expect("under the limit");
            prop_assert_eq!((kept.cost, kept.modes, kept.levels, kept.recon), (full.cost, full.modes, full.levels, full.recon));
        }
    }

    #[test]
    fn intra8x8_limit_cuts_exactly_at_the_full_cost(nb in neighbours(), src in samples::<256>()) {
        for k in kernels() {
            let lam = lambda(nb.ctx.qp);
            let full = luma8::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, u32::MAX).expect("no limit");
            prop_assert!(luma8::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, full.cost).is_none());
            let kept = luma8::encode(&nb, &src, lam, MAX_LEVEL, Metric::Satd, &k, full.cost + 1).expect("under the limit");
            prop_assert_eq!((kept.cost, kept.modes, kept.levels, kept.recon), (full.cost, full.modes, full.levels, full.recon));
        }
    }

    /// The decision equals the rule applied to the three full searches: Intra_8x8 when it is
    /// cheaper than Intra_16x16 and no dearer than Intra_4x4, else Intra_4x4 when cheaper
    /// than Intra_16x16, else Intra_16x16.
    #[test]
    fn decision_is_the_full_searches_choice(
        nb in neighbours(),
        y in samples::<256>(),
        intra8x8 in any::<bool>(),
    ) {
        let src = MbPixels { y, cb: [128; 64], cr: [128; 64] };
        for k in kernels() {
            let lam = lambda(nb.ctx.qp);
            let (mode16, satd16) = luma16::choose(&nb, &y, Metric::Satd, &k);
            let cost16 = satd16 + lam * I16X16_MB_BITS;
            let i4 = luma4::encode(&nb, &y, lam, MAX_LEVEL, Metric::Satd, &k, u32::MAX).expect("no limit");
            let cost4 = i4.cost + lam * I4X4_MB_BITS;
            let i8 = intra8x8.then(|| luma8::encode(&nb, &y, lam, MAX_LEVEL, Metric::Satd, &k, u32::MAX).expect("no limit"));
            let want = match &i8 {
                Some(i8) if i8.cost + lam * I8X8_MB_BITS < cost16 && i8.cost + lam * I8X8_MB_BITS <= cost4 => {
                    LumaMode::I8x8 { modes: i8.modes }
                }
                _ if cost4 < cost16 => LumaMode::I4x4 { modes: i4.modes },
                _ => LumaMode::I16x16 { mode: mode16 },
            };
            let mut got = MbState::new();
            analyse_mb(&nb, &src, &params(k, intra8x8), &mut got);
            prop_assert_eq!(got.head.luma_mode, want);
        }
    }

    /// A search with running cost `blocks` continues exactly while its macroblock cost
    /// (`blocks + mb_bits`) could still be chosen against `bound`: below it, or, when ties
    /// go to this mode, not above it (Intra_8x8 wins a tie with Intra_4x4).
    #[test]
    fn search_limit_is_exact(bound in 0u32..1 << 30, ties in any::<bool>(), mb_bits in 0u32..1 << 20, blocks in 0u32..1 << 30) {
        let total = u64::from(blocks) + u64::from(mb_bits);
        let chosen = if ties { total <= u64::from(bound) } else { total < u64::from(bound) };
        prop_assert_eq!(blocks < search_limit(bound, ties, mb_bits), chosen);
        let edge = (u64::from(bound) + u64::from(ties)).saturating_sub(u64::from(mb_bits)) as u32;
        prop_assert_eq!(search_limit(bound, ties, mb_bits), edge);
    }
}
