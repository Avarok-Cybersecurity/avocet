//! The batched bS of a macroblock (`deblock::mb_bs`) against `strength::bs` evaluated per
//! segment (the reference, written from 8.7.2.1): intra and inter macroblocks on either
//! side, coded blocks, one and two lists, reference lists that map indices to the same or
//! to other pictures, vectors near the 4-quarter-sample limit, neighbours absent.

use avocet_core::deblock::strength::{self, EdgeMb, Side};
use avocet_core::deblock::{MbBs, MbSide, mb_bs};
use avocet_core::inter::{BlockMotion, Mv};
use proptest::prelude::*;

fn motion(refs: i8) -> impl Strategy<Value = BlockMotion> {
    (0..refs, -6i16..6, -6i16..6).prop_map(|(r, x, y)| BlockMotion {
        ref_idx: r,
        mv: Mv { x, y },
    })
}

/// A list-1 block motion: unused (refIdx -1) or as list 0.
fn motion1() -> impl Strategy<Value = BlockMotion> {
    prop_oneof![1 => Just(BlockMotion::INTRA), 2 => motion(2)]
}

/// One macroblock: intra, P (one list) or B (two lists, a block using list 0, 1 or both).
fn edge_mb() -> impl Strategy<Value = EdgeMb> {
    let p = (any::<u16>(), prop::array::uniform16(motion(3))).prop_map(|(coded, motion)| EdgeMb {
        intra: false,
        coded,
        motion,
        motion1: None,
    });
    let b = (
        any::<u16>(),
        prop::array::uniform16(prop_oneof![1 => Just(BlockMotion::INTRA), 3 => motion(2)]),
        prop::array::uniform16(motion1()),
    )
        .prop_map(|(coded, mut m0, m1)| {
            for (a, b) in m0.iter_mut().zip(&m1) {
                if a.ref_idx < 0 && b.ref_idx < 0 {
                    *a = BlockMotion { ref_idx: 0, mv: b.mv };
                }
            }
            EdgeMb {
                intra: false,
                coded,
                motion: m0,
                motion1: Some(m1),
            }
        });
    let intra = any::<u16>().prop_map(|coded| EdgeMb {
        intra: true,
        coded,
        motion: [BlockMotion::INTRA; 16],
        motion1: None,
    });
    prop_oneof![1 => intra, 3 => p, 2 => b]
}

/// RefPicList0 and RefPicList1 as picture identities: distinct, or indices sharing pictures.
fn lists() -> impl Strategy<Value = (Vec<u32>, Vec<u32>)> {
    prop_oneof![
        Just((vec![5, 6, 7], vec![6, 5])),
        Just((vec![5, 5, 9], vec![5, 9])),
        Just((vec![1, 2, 3], vec![4, 1]))
    ]
}

fn side<'a>(s: &MbSide<'a>, blk: (usize, usize)) -> Side<'a> {
    Side {
        mb: s.mb,
        blk,
        refs: s.refs,
        refs1: s.refs1,
    }
}

/// bS of every segment by the per-segment reference.
fn reference(cur: &MbSide, left: Option<&MbSide>, top: Option<&MbSide>) -> MbBs {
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
    #![proptest_config(ProptestConfig::with_cases(4096))]
    #[test]
    fn batched_bs_equals_per_segment(
        mbs in prop::array::uniform3(edge_mb()),
        lists in prop::array::uniform3(lists()),
        present in prop::array::uniform2(any::<bool>()),
    ) {
        // A picture's macroblocks are all P or all may be B: keep the two kinds apart.
        let bi = mbs.iter().any(|m| m.motion1.is_some());
        let mbs = mbs.map(|m| if bi && !m.intra && m.motion1.is_none() {
            EdgeMb { motion1: Some([BlockMotion::INTRA; 16]), ..m }
        } else { m });
        let s: Vec<MbSide> = (0..3).map(|i| MbSide { mb: &mbs[i], refs: &lists[i].0, refs1: &lists[i].1 }).collect();
        let (left, top) = (present[0].then_some(&s[1]), present[1].then_some(&s[2]));
        prop_assert_eq!(mb_bs(&s[0], left, top), reference(&s[0], left, top));
    }
}

#[test]
fn intra_and_absent_edges() {
    let intra = EdgeMb {
        intra: true,
        coded: 0,
        motion: [BlockMotion::INTRA; 16],
        motion1: None,
    };
    let still = EdgeMb {
        intra: false,
        coded: 0,
        motion: [BlockMotion {
            ref_idx: 0,
            mv: Mv::ZERO,
        }; 16],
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
