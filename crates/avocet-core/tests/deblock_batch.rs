//! The batched bS of a macroblock (`deblock::mb_bs`) against `common::strength::bs` evaluated
//! for each pair of 4x4 blocks (the reference, written from 8.7.2.1), both from the same
//! macroblock records: intra and inter macroblocks on either side, coded blocks singly and in
//! whole 8x8 blocks as the 8x8 transform sets them, each quadrant with its own motion or all
//! with one, one and two lists, reference lists that map indices to the same or to other
//! pictures, vectors near the 4-quarter-sample limit, neighbours absent.

mod common;

use avocet_core::analysis::{LumaMode, MbRecord};
use avocet_core::deblock::strength::EdgeMb;
use avocet_core::deblock::{MbBs, MbSide, mb_bs};
use avocet_core::inter::{BiMotion, BlockMotion, Mv};
use common::state::head;
use common::strength::{self, Side};
use proptest::prelude::*;

/// Vectors differ by up to 10, so differences of 3 and of 4 are both common.
fn one_list(refs: i8) -> impl Strategy<Value = BlockMotion> {
    (0..refs, -5i16..6, -5i16..6).prop_map(|(ref_idx, x, y)| BlockMotion {
        ref_idx,
        mv: Mv { x, y },
    })
}

/// A quadrant of a P macroblock.
fn p_quadrant() -> impl Strategy<Value = BiMotion> {
    one_list(3).prop_map(|l0| BiMotion {
        l0,
        l1: BlockMotion::INTRA,
    })
}

/// A quadrant of a B picture's macroblock: list 0, list 1 or both.
fn b_quadrant() -> impl Strategy<Value = BiMotion> {
    (0..4u8, one_list(2), one_list(2)).prop_map(|(lists, l0, l1)| match lists {
        0 => BiMotion {
            l0,
            l1: BlockMotion::INTRA,
        },
        1 => BiMotion {
            l0: BlockMotion::INTRA,
            l1,
        },
        _ => BiMotion { l0, l1 },
    })
}

/// Four quadrants' motions, all of them equal in one macroblock of three.
fn quadrants<S: Strategy<Value = BiMotion>>(one: fn() -> S) -> impl Strategy<Value = [BiMotion; 4]> {
    prop_oneof![
        1 => one().prop_map(|m| [m; 4]),
        2 => prop::array::uniform4(one()),
    ]
}

/// Coded 4x4 blocks: none, any set, or whole 8x8 blocks.
fn coded() -> impl Strategy<Value = u16> {
    prop_oneof![
        2 => Just(0),
        2 => any::<u16>(),
        1 => (0..16u16).prop_map(|q| (0..4).filter(|k| q >> k & 1 == 1).map(|k| 0x0033 << [0, 2, 8, 10][k]).sum()),
    ]
}

fn of_parts(mut record: MbRecord, coded: u16, motion: [BiMotion; 4]) -> MbRecord {
    record.coded = coded;
    record.motion = motion;
    record
}

/// A macroblock of a P picture, or of a B picture (`bi`), one in six of them intra.
fn record(bi: bool) -> impl Strategy<Value = MbRecord> {
    let motion = if bi {
        quadrants(b_quadrant).boxed()
    } else {
        quadrants(p_quadrant).boxed()
    };
    let inter = (coded(), motion).prop_map(|(coded, motion)| of_parts(MbRecord::BLANK, coded, motion));
    let intra = coded().prop_map(|coded| {
        let intra = MbRecord::of(&head(LumaMode::I16x16 { mode: 2 }), true);
        of_parts(intra, coded, intra.motion)
    });
    prop_oneof![1 => intra, 5 => inter]
}

/// The current, left and upper macroblocks of one picture, and whether it is a B picture.
fn picture() -> impl Strategy<Value = (bool, [MbRecord; 3])> {
    any::<bool>().prop_flat_map(|bi| (Just(bi), prop::array::uniform3(record(bi))))
}

/// RefPicList0 and RefPicList1 as picture identities: distinct, or indices sharing pictures.
fn lists() -> impl Strategy<Value = (Vec<u32>, Vec<u32>)> {
    prop_oneof![
        Just((vec![5, 6, 7], vec![6, 5])),
        Just((vec![5, 5, 9], vec![5, 9])),
        Just((vec![1, 2, 3], vec![4, 1]))
    ]
}

/// A macroblock as the reference reads it: 16 block motions, and its slice's lists.
type RefMb<'a> = (strength::EdgeMb, &'a (Vec<u32>, Vec<u32>));

/// bS of every segment by the per-segment reference.
fn reference(cur: &RefMb, left: Option<&RefMb>, top: Option<&RefMb>) -> MbBs {
    fn side<'a>((mb, lists): &'a RefMb, blk: (usize, usize)) -> Side<'a> {
        Side {
            mb,
            blk,
            refs: &lists.0,
            refs1: &lists.1,
        }
    }
    core::array::from_fn(|d| {
        let vertical = d == 0;
        let nb = if vertical { left } else { top };
        core::array::from_fn(|e| {
            core::array::from_fn(|k| {
                let (q, p) = if vertical {
                    ((e, k), ((e + 3) % 4, k))
                } else {
                    ((k, e), (k, (e + 3) % 4))
                };
                let p_mb = match (e, nb) {
                    (0, None) => return 0,
                    (0, Some(n)) => n,
                    _ => cur,
                };
                strength::bs(&side(p_mb, p), &side(cur, q), e == 0)
            })
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]
    #[test]
    fn batched_bs_equals_per_segment(
        (bi, records) in picture(),
        lists in prop::array::uniform3(lists()),
        present in prop::array::uniform2(any::<bool>()),
    ) {
        let mbs = records.map(|r| EdgeMb::of_kind(&r, bi));
        let s: [MbSide; 3] =
            core::array::from_fn(|i| MbSide { mb: &mbs[i], refs: &lists[i].0, refs1: &lists[i].1 });
        let r: [RefMb; 3] =
            core::array::from_fn(|i| (strength::EdgeMb::of_kind(&records[i], bi), &lists[i]));
        prop_assert_eq!(
            mb_bs(&s[0], present[0].then_some(&s[1]), present[1].then_some(&s[2])),
            reference(&r[0], present[0].then_some(&r[1]), present[1].then_some(&r[2]))
        );
    }
}

#[test]
fn intra_and_absent_edges() {
    let intra = EdgeMb {
        intra: true,
        coded: 0,
        motion: [BlockMotion::INTRA; 4],
        motion1: None,
    };
    let still = EdgeMb {
        intra: false,
        coded: 0,
        motion: [BlockMotion {
            ref_idx: 0,
            mv: Mv::ZERO,
        }; 4],
        motion1: None,
    };
    let refs = [3u32];
    let (i, s) = (
        MbSide {
            mb: &intra,
            refs: &refs,
            refs1: &[],
        },
        MbSide {
            mb: &still,
            refs: &refs,
            refs1: &[],
        },
    );
    assert_eq!(mb_bs(&i, None, None), [[[0; 4], [3; 4], [3; 4], [3; 4]]; 2]);
    assert_eq!(
        mb_bs(&s, Some(&i), Some(&s)),
        [[[4; 4], [0; 4], [0; 4], [0; 4]], [[0; 4]; 4]]
    );
    assert_eq!(mb_bs(&s, Some(&s), Some(&s)), [[[0; 4]; 4]; 2]);
}
