//! WP9 round 4: the per-macroblock summary (`MbSummary`) that the slice writer derives once
//! and carries must equal the derivations from the levels, and the neighbour context read
//! from the slice coder's window (entries carrying the summaries) must equal the one derived
//! from the macroblocks' heads (tests/common/gather.rs).

mod common;

use avocet_core::analysis::{BPred, InterPred, LumaMode, MbCtx, MbHead, MbRecord, MbState};
use avocet_core::entropy::{MbSummary, SliceKind, SyntaxCtx};
use avocet_core::inter::{BiMotion, BlockMotion, Mv, Partition};
use avocet_core::intra::modes::block_at;
use avocet_core::params::Geometry;
use common::state::{Lists, state};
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

/// The modes of B slices, each quadrant and list with its own motion where it can have.
fn b_mode() -> impl Strategy<Value = LumaMode> {
    let one = (-1i8..3, -64i16..64, -64i16..64).prop_map(|(ref_idx, x, y)| BlockMotion {
        ref_idx,
        mv: Mv { x, y },
    });
    let both = (one.clone(), one).prop_map(|(l0, l1)| BiMotion { l0, l1 });
    prop_oneof![
        (any::<bool>(), prop::array::uniform4(both.clone()))
            .prop_map(|(skip, motion)| LumaMode::BDirect { skip, motion }),
        both.prop_map(|motion| LumaMode::BInter(BPred {
            motion,
            mvd: [Mv::ZERO; 2]
        })),
    ]
}

/// Levels as flat vectors (nested array strategies overflow the test thread's stack), and
/// the state holding them.
fn macroblock() -> impl Strategy<Value = Box<(MbState, Lists)>> {
    (mode(), 0u8..4, prop::collection::vec(level(), 16 + 256 + 8 + 128)).prop_map(|(luma_mode, chroma_mode, v)| {
        let i16 = matches!(luma_mode, LumaMode::I16x16 { .. });
        let skip = matches!(luma_mode, LumaMode::PSkip { .. });
        let at = |i: usize| if skip { 0 } else { v[i] };
        // Intra_16x16 keeps its DC out of the 4x4 lists; chroma AC lists keep entry 0 zero.
        let lists = Lists {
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
        };
        Box::new((state(luma_mode, chroma_mode, 26, &lists), lists))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn summary_equals_the_levels_derivations(mb in macroblock()) {
        let (d, l) = (&mb.0.head, &mb.1);
        let s = MbSummary::of(d);
        // Counted here from the levels: the head carries only their map.
        let count = |l: &[i32]| l.iter().filter(|&&v| v != 0).count() as u8;
        prop_assert_eq!(s.luma, core::array::from_fn(|b| count(&l.luma[b])));
        prop_assert_eq!(s.chroma, core::array::from_fn(|c| core::array::from_fn(|b| count(&l.chroma_ac[c][b]))));
        let quads = (0..4).filter(|&q| (4 * q..4 * q + 4).any(|b| count(&l.luma[b]) > 0)).fold(0, |m, q| m | 1 << q);
        prop_assert_eq!(s.cbp_luma, if d.is_i16x16() && quads != 0 { 15 } else { quads });
        let any = |lists: &[[i32; 4]]| lists.iter().any(|l| count(l) > 0);
        let ac = l.chroma_ac.iter().flatten().any(|l| count(l) > 0);
        prop_assert_eq!(s.cbp_chroma, if ac { 2 } else { u8::from(any(&l.chroma_dc)) });
        prop_assert_eq!((s.cbp_luma, s.cbp_chroma), (d.cbp_luma(), d.cbp_chroma()));
        prop_assert_eq!(MbHead::codes_qp_delta_of(d.is_i16x16(), s.cbp_luma, s.cbp_chroma), d.codes_qp_delta());
        prop_assert_eq!(s.luma_dc_coded, d.is_i16x16() && l.luma_dc.iter().any(|&v| v != 0));
        prop_assert_eq!(s.chroma_dc_coded, l.chroma_dc.map(|dc| dc.iter().any(|&v| v != 0)));
    }

    /// The record keeps the head's type, motion of every 4x4 block and coded blocks, and
    /// settling a run of records gives the QPs settling their heads gives.
    #[test]
    fn records_say_what_the_heads_say(
        mbs in prop::collection::vec((macroblock(), prop::option::of(b_mode()), 1u8..52, any::<bool>()), 1..12),
        first in 1u8..52,
    ) {
        let head = |(mb, b, qp, t8): &(Box<(MbState, Lists)>, Option<LumaMode>, u8, bool)| {
            let h = MbHead { qp: *qp, ..mb.0.head };
            let h = match b {
                Some(luma_mode) if !h.is_intra() => MbHead { luma_mode: *luma_mode, ..h },
                _ => h,
            };
            let inter_8x8 = *t8 && !h.is_intra() && !h.is_skip() && h.map.luma != [0; 16];
            MbHead { inter_8x8, ..h }
        };
        let mut heads: Vec<MbHead> = mbs.iter().map(head).collect();
        let mut records: Vec<MbRecord> = heads.iter().map(MbRecord::of).collect();
        for (r, h) in records.iter().zip(&heads) {
            prop_assert_eq!((r.is_intra(), r.is_skip(), r.transform_8x8()), (h.is_intra(), h.is_skip(), h.transform_8x8()));
            for i in 0..16 {
                let (bx, by) = (i % 4, i / 4);
                prop_assert_eq!(r.motion[2 * (by / 2) + bx / 2], common::state::bi_motion(h, bx, by));
                // 8.7.2.1: with the 8x8 transform, whether the 8x8 block holding it has levels.
                let (b, b8) = (block_at(bx, by), block_at(bx, by) / 4);
                let of = if h.transform_8x8() { 4 * b8..4 * b8 + 4 } else { b..b + 1 };
                prop_assert_eq!(r.coded >> i & 1 != 0, h.map.luma[of].iter().any(|&sig| sig != 0));
            }
            // 8.4.1.2.1: list 0's motion where the block uses list 0, else list 1's.
            let corner = |x, y| {
                let m = common::state::bi_motion(h, x, y);
                if m.l0.ref_idx >= 0 { m.l0 } else { m.l1 }
            };
            prop_assert_eq!(r.corners(), [corner(0, 0), corner(3, 0), corner(0, 3), corner(3, 3)]);
        }
        MbRecord::settle(&mut records, first);
        let mut pred = first;
        for (h, r) in heads.iter_mut().zip(&records) {
            h.settle(pred);
            pred = h.qp;
            prop_assert_eq!(r.qp, h.qp);
        }
    }

    /// Macroblock 4 of a 3-wide picture: A is 3 and B is 1, in one slice or with the slice
    /// starting at 3 (B, C and D unavailable).
    #[test]
    fn windowed_context_gives_the_derived_context(mbs in prop::collection::vec(macroblock(), 5), first in prop_oneof![Just(0usize), Just(3)]) {
        let geo = Geometry::new(48, 32).expect("size");
        let kind = SliceKind::P { num_ref_idx_active: 2 };
        let ds: Vec<MbHead> = mbs.iter().map(|mb| mb.0.head).collect();
        let part = &ds[first..];
        let mut got = None;
        common::gather::walk(part, |i| MbCtx::new(&geo, first + i, first, 0, 26), true, |i, _, win| {
            if first + i == 4 {
                got = Some(common::gather::read(&SyntaxCtx::from_window(kind, win, &ds[4], &MbSummary::of(&ds[4]))));
            }
        });
        let ctx = MbCtx::new(&geo, 4, first, 0, 26);
        prop_assert_eq!(got, Some(common::gather::syntax(kind, &ds[first..4], &ds[4], &ctx)));
    }
}
