//! WP9 round 4: the per-macroblock summary (`MbSummary`) that the slice writer derives once
//! and carries must equal the decision's own derivations, and the neighbour context read
//! from the slice coder's window (entries carrying the summaries) must equal the one derived
//! from the decisions (tests/common/gather.rs).

mod common;

use avocet_core::analysis::{InterPred, LevelCounts, LumaMode, MbCtx, MbDecision};
use avocet_core::entropy::{MbSummary, SliceKind, SyntaxCtx};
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
        Box::new(
            MbDecision {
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
                counts: LevelCounts::default(),
            }
            .recounted(),
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn summary_equals_the_decisions_derivations(d in decision()) {
        let s = MbSummary::of(&d);
        // Counted here from the levels: the decision carries its counts.
        let count = |l: &[i32]| l.iter().filter(|&&v| v != 0).count() as u8;
        prop_assert_eq!(s.luma, core::array::from_fn(|b| count(&d.luma[b])));
        prop_assert_eq!(s.chroma, core::array::from_fn(|c| core::array::from_fn(|b| count(&d.chroma_ac[c][b]))));
        let quads = (0..4).filter(|&q| (4 * q..4 * q + 4).any(|b| count(&d.luma[b]) > 0)).fold(0, |m, q| m | 1 << q);
        prop_assert_eq!(s.cbp_luma, if d.is_i16x16() && quads != 0 { 15 } else { quads });
        let any = |lists: &[[i32; 4]]| lists.iter().any(|l| count(l) > 0);
        let ac = d.chroma_ac.iter().flatten().any(|l| count(l) > 0);
        prop_assert_eq!(s.cbp_chroma, if ac { 2 } else { u8::from(any(&d.chroma_dc)) });
        prop_assert_eq!((s.cbp_luma, s.cbp_chroma), (d.cbp_luma(), d.cbp_chroma()));
        prop_assert_eq!(MbDecision::codes_qp_delta_of(d.is_i16x16(), s.cbp_luma, s.cbp_chroma), d.codes_qp_delta());
        prop_assert_eq!(s.luma_dc_coded, d.is_i16x16() && d.luma_dc.iter().any(|&v| v != 0));
        prop_assert_eq!(s.chroma_dc_coded, d.chroma_dc.map(|dc| dc.iter().any(|&v| v != 0)));
    }

    /// Macroblock 4 of a 3-wide picture: A is 3 and B is 1, in one slice or with the slice
    /// starting at 3 (B, C and D unavailable).
    #[test]
    fn windowed_context_gives_the_derived_context(ds in prop::collection::vec(decision(), 5), first in prop_oneof![Just(0usize), Just(3)]) {
        let geo = Geometry::new(48, 32).expect("size");
        let kind = SliceKind::P { num_ref_idx_active: 2 };
        let ds: Vec<MbDecision> = ds.into_iter().map(|d| *d).collect();
        let part = &ds[first..];
        let mut got = None;
        common::gather::walk(part, |i| MbCtx::new(&geo, first + i, first, 0, 26), true, |i, _, win| {
            if first + i == 4 {
                got = Some(SyntaxCtx::from_window(kind, win, &ds[4], &MbSummary::of(&ds[4])));
            }
        });
        let ctx = MbCtx::new(&geo, 4, first, 0, 26);
        prop_assert_eq!(got, Some(common::gather::syntax(kind, &ds[first..4], &ds[4], &ctx)));
    }
}
