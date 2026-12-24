//! WP9 round 4: the per-macroblock summary (`MbSummary`) that the slice writer derives once
//! and carries must equal the decision's own derivations, and the neighbour context gathered
//! from carried summaries must equal the one gathered from the decisions.

use avocet_core::analysis::{InterPred, LumaMode, MbCtx, MbDecision};
use avocet_core::entropy::{MbSummary, NbMb, SliceKind, Summaries, SyntaxCtx};
use avocet_core::inter::{Mv, Partition};
use avocet_core::params::Geometry;
use proptest::prelude::*;

fn level() -> impl Strategy<Value = i32> {
    prop_oneof![8 => Just(0), 1 => -3i32..=3, 1 => -2000i32..=2000]
}

fn mode() -> impl Strategy<Value = LumaMode> {
    let mv = (-64i16..64, -64i16..64).prop_map(|(x, y)| Mv { x, y });
    let part = prop_oneof![
        Just(Partition::P16x16),
        Just(Partition::P16x8),
        Just(Partition::P8x16),
        Just(Partition::P8x8)
    ];
    prop_oneof![
        (0u8..4).prop_map(|mode| LumaMode::I16x16 { mode }),
        prop::array::uniform16(0u8..9).prop_map(|modes| LumaMode::I4x4 { modes }),
        prop::array::uniform4(0u8..9).prop_map(|modes| LumaMode::I8x8 { modes }),
        mv.clone().prop_map(|mv| LumaMode::PSkip { mv }),
        (
            part,
            prop::array::uniform4(0u8..2),
            prop::array::uniform4(mv.clone()),
            prop::array::uniform4(mv)
        )
            .prop_map(|(part, ref_idx, mv, mvd)| LumaMode::Inter(InterPred { part, ref_idx, mv, mvd })),
    ]
}

/// Levels as flat vectors (nested array strategies overflow the test thread's stack).
fn decision() -> impl Strategy<Value = Box<MbDecision>> {
    (mode(), 0u8..4, prop::collection::vec(level(), 16 + 256 + 8 + 128)).prop_map(|(luma_mode, chroma_mode, v)| {
        let i16 = matches!(luma_mode, LumaMode::I16x16 { .. });
        let skip = matches!(luma_mode, LumaMode::PSkip { .. });
        let at = |i: usize| if skip { 0 } else { v[i] };
        // Intra_16x16 keeps its DC out of the 4x4 lists; chroma AC lists keep entry 0 zero.
        Box::new(MbDecision {
            luma_mode,
            chroma_mode,
            qp: 26,
            luma_dc: core::array::from_fn(&at),
            luma: core::array::from_fn(|b| {
                core::array::from_fn(|k| if i16 && k == 0 { 0 } else { at(16 + 16 * b + k) })
            }),
            chroma_dc: core::array::from_fn(|c| core::array::from_fn(|k| at(272 + 4 * c + k))),
            chroma_ac: core::array::from_fn(|c| {
                core::array::from_fn(|b| {
                    core::array::from_fn(|k| if k == 0 { 0 } else { at(280 + 64 * c + 16 * b + k) })
                })
            }),
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn summary_equals_the_decisions_derivations(d in decision()) {
        let s = MbSummary::of(&d);
        prop_assert_eq!(s.luma, core::array::from_fn(|b| d.luma_total_coeff(b)));
        prop_assert_eq!(s.chroma, core::array::from_fn(|c| core::array::from_fn(|b| d.chroma_total_coeff(c, b))));
        prop_assert_eq!(s.cbp_luma, d.cbp_luma());
        prop_assert_eq!(s.cbp_chroma, d.cbp_chroma());
        prop_assert_eq!(MbDecision::codes_qp_delta_of(d.is_i16x16(), s.cbp_luma, s.cbp_chroma), d.codes_qp_delta());
        prop_assert_eq!(NbMb::with(&d, &s), NbMb::of(&d));
        prop_assert_eq!(s.luma_dc_coded, d.is_i16x16() && d.luma_dc.iter().any(|&v| v != 0));
        prop_assert_eq!(s.chroma_dc_coded, d.chroma_dc.map(|dc| dc.iter().any(|&v| v != 0)));
    }

    /// Macroblock 4 of a 3-wide picture: A is 3 and B is 1, in one slice or with the slice
    /// starting at 3 (B unavailable) or at 4 (neither).
    #[test]
    fn carried_summaries_give_the_gathered_context(ds in prop::collection::vec(decision(), 5), first in prop_oneof![Just(0usize), Just(3), Just(4)]) {
        let geo = Geometry::new(48, 32).expect("size");
        let ctx = MbCtx::new(&geo, 4, first, 0, 26);
        let kind = SliceKind::P { num_ref_idx_active: 2 };
        let ds: Vec<MbDecision> = ds.into_iter().map(|d| *d).collect();
        let sum: Vec<MbSummary> = ds.iter().map(MbSummary::of).collect();
        let sums = Summaries {
            cur: &sum[4],
            a: ctx.avail.a.then(|| &sum[3]),
            b: ctx.avail.b.then(|| &sum[1]),
        };
        let before = &ds[first..4];
        prop_assert_eq!(
            SyntaxCtx::gather_with(kind, before, &ds[4], &ctx, &sums),
            SyntaxCtx::gather(kind, before, &ds[4], &ctx)
        );
    }
}
