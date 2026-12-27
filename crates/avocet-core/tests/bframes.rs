//! The B-picture rules of the core, each against the standard's text: RefPicList0/1
//! initialisation for B frames (8.2.4.2.3), spatial direct prediction (8.4.1.2.2), bS for
//! bi-predicted blocks (8.7.2.1), the B mb_type bin strings and contexts (Table 9-37,
//! 9.3.3.1.1.3), the B frame QP offset (spec 05 §1) and pic_order_cnt_lsb's range.

use avocet_core::analysis::{BPred, LumaMode, MbRecord};
use avocet_core::deblock::{MbSide, mb_bs, strength as shipped};
use avocet_core::entropy::cabac::inter;
use avocet_core::frame::{Dpb, Picture, RefPicture};
use avocet_core::inter::direct::{col_zero, min_positive, spatial};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::{BiMotion, BlockMotion, Mv};
use avocet_core::params::Geometry;
use avocet_core::syntax::sps::log2_max_poc_lsb;

mod common;
use common::bins::{ctx_bins, record};
use common::state::head;
use common::strength::{self, EdgeMb, Side};

fn pic(frame_num: u32, poc: i32) -> RefPicture {
    let p = Picture::new(&Geometry::new(16, 16).expect("geometry"));
    let mut r = RefPicture::new(&p, frame_num, 100 + frame_num);
    r.poc = poc;
    r
}

fn pocs(l: &[&RefPicture]) -> Vec<i32> {
    l.iter().map(|r| r.poc).collect()
}

#[test]
fn b_lists_order_by_poc_8_2_4_2_3() {
    let mut dpb = Dpb::new(4, 4);
    for (f, poc) in [(1, 0), (2, 8), (3, 4), (4, 16)] {
        assert!(dpb.insert(pic(f, poc)).is_none());
    }
    let (l0, l1) = dpb.lists_b(10);
    assert_eq!(
        pocs(&l0),
        [8, 4, 0, 16],
        "earlier by descending POC, then later ascending"
    );
    assert_eq!(
        pocs(&l1),
        [16, 8, 4, 0],
        "later by ascending POC, then earlier descending"
    );
    let mut past = Dpb::new(2, 4);
    past.insert(pic(1, 0));
    past.insert(pic(2, 4));
    let (l0, l1) = past.lists_b(6);
    assert_eq!(pocs(&l0), [4, 0]);
    assert_eq!(
        pocs(&l1),
        [0, 4],
        "a list 1 equal to list 0 has its first two entries swapped"
    );
}

fn bm(ref_idx: i8, x: i16, y: i16) -> BlockMotion {
    BlockMotion {
        ref_idx,
        mv: Mv::new(x, y),
    }
}

/// Neighbours A (left), B (top) and C (top right) of a macroblock, all blocks alike.
fn around(a: Option<BlockMotion>, b: Option<BlockMotion>, c: Option<BlockMotion>) -> MotionNb {
    MotionNb {
        left: [a; 4],
        top: [b; 4],
        top_right: c,
        top_left: None,
    }
}

#[test]
fn min_positive_and_col_zero() {
    assert_eq!(min_positive(1, 0), 0);
    assert_eq!(min_positive(-1, 2), 2);
    assert_eq!(min_positive(-1, -1), -1);
    assert!(col_zero(bm(0, 1, -1)));
    assert!(!col_zero(bm(0, 2, 0)), "a component outside -1..=1");
    assert!(!col_zero(bm(1, 0, 0)), "refIdxCol 1");
    assert!(!col_zero(BlockMotion::INTRA), "an intra co-located block");
}

#[test]
fn spatial_direct_8_4_1_2_2() {
    let still = [bm(0, 0, 0); 4];
    let moving = [bm(0, 8, 8); 4];
    // No neighbour predicts from either list: both lists, index 0, zero vectors.
    let none = around(None, None, None);
    let m = spatial([&none, &none], &moving);
    assert!(m.iter().all(|q| *q
        == BiMotion {
            l0: bm(0, 0, 0),
            l1: bm(0, 0, 0)
        }));
    // List 0 from A, B, C (median), list 1 unused by every neighbour.
    let l0 = around(Some(bm(0, 4, 0)), Some(bm(0, 8, 4)), Some(bm(0, 12, -4)));
    let unused = around(
        Some(BlockMotion::INTRA),
        Some(BlockMotion::INTRA),
        Some(BlockMotion::INTRA),
    );
    let m = spatial([&l0, &unused], &moving);
    assert!(m.iter().all(|q| *q
        == BiMotion {
            l0: bm(0, 8, 0),
            l1: BlockMotion::INTRA
        }));
    // A still co-located block zeroes a reference-index-0 list's vector, per quadrant.
    let l1 = around(Some(bm(0, -4, 0)), None, None);
    let col = [still[0], moving[1], moving[2], still[3]];
    let m = spatial([&l0, &l1], &col);
    assert_eq!(
        m[0],
        BiMotion {
            l0: bm(0, 0, 0),
            l1: bm(0, 0, 0)
        }
    );
    assert_eq!(
        m[1],
        BiMotion {
            l0: bm(0, 8, 0),
            l1: bm(0, -4, 0)
        }
    );
    assert_eq!(m[3], m[0]);
    // MinPositive picks the smallest non-negative index; index 1 keeps its vector.
    let l0 = around(Some(bm(1, 4, 4)), Some(bm(2, 0, 0)), None);
    let m = spatial([&l0, &unused], &still);
    assert_eq!(m[0].l0, bm(1, 4, 4), "only A has index 1: its vector (8.4.1.3.1)");
}

fn b_mb(motion: BiMotion) -> MbRecord {
    let mvd = [Mv::ZERO; 2];
    MbRecord::of(&head(LumaMode::BInter(BPred { motion, mvd })), true)
}

/// bS across a macroblock edge by the reference, which the encoder's must equal.
fn bs_b(p: BiMotion, q: BiMotion) -> u8 {
    let (l0, l1) = ([10, 11], [11, 10]);
    let shipped = [p, q].map(|m| shipped::EdgeMb::of_kind(&b_mb(m), true));
    let [left, cur] = shipped.each_ref().map(|mb| MbSide {
        mb,
        refs: &l0,
        refs1: &l1,
    });
    let (p, q) = (EdgeMb::of_kind(&b_mb(p), true), EdgeMb::of_kind(&b_mb(q), true));
    let side = |mb, blk| Side {
        mb,
        blk,
        refs: &l0,
        refs1: &l1,
    };
    let want = strength::bs(&side(&p, (3, 0)), &side(&q, (0, 0)), true);
    assert_eq!(mb_bs(&cur, Some(&left), None)[0][0], [want; 4], "the encoder's bS");
    want
}

#[test]
fn bs_of_bi_predicted_blocks_8_7_2_1() {
    let un = BlockMotion::INTRA;
    let bi = |a: BlockMotion, b: BlockMotion| BiMotion { l0: a, l1: b };
    // L0 index 0 and L1 index 1 are picture 10; L0 index 1 and L1 index 0 picture 11.
    assert_eq!(
        bs_b(bi(bm(0, 0, 0), un), bi(un, bm(1, 0, 0))),
        0,
        "the same picture through either list"
    );
    assert_eq!(bs_b(bi(bm(0, 0, 0), un), bi(un, bm(0, 0, 0))), 1, "different pictures");
    assert_eq!(
        bs_b(bi(bm(0, 0, 0), un), bi(bm(0, 0, 0), bm(0, 0, 0))),
        1,
        "one vector against two"
    );
    // Two pictures each: vectors compared per picture, whichever list holds them.
    let p = bi(bm(0, 0, 0), bm(0, 8, 0));
    assert_eq!(
        bs_b(p, bi(bm(1, 8, 0), bm(1, 0, 0))),
        0,
        "same pictures crossed, same vectors"
    );
    assert_eq!(bs_b(p, bi(bm(1, 8, 0), bm(1, 4, 0))), 1, "picture 10's vectors 4 apart");
    // Both vectors on one picture: bS 1 only when both pairings differ.
    let p = bi(bm(0, 0, 0), bm(1, 8, 0));
    assert_eq!(bs_b(p, bi(bm(0, 8, 0), bm(1, 0, 0))), 0, "the crossed pairing matches");
    assert_eq!(bs_b(p, bi(bm(0, 4, 0), bm(1, 4, 0))), 1, "neither pairing matches");
}

#[test]
fn b_mb_type_bins_table_9_37() {
    let b = |t, inc0| record(|r| inter::mb_type_b_inter(r, t, inc0));
    assert_eq!(b(0, 0), ctx_bins(&[(27, 0)]), "B_Direct_16x16");
    assert_eq!(b(1, 2), ctx_bins(&[(29, 1), (30, 0), (32, 0)]), "B_L0_16x16");
    assert_eq!(b(2, 1), ctx_bins(&[(28, 1), (30, 0), (32, 1)]), "B_L1_16x16");
    assert_eq!(
        b(3, 0),
        ctx_bins(&[(27, 1), (30, 1), (31, 0), (32, 0), (32, 0), (32, 0)]),
        "B_Bi_16x16: binIdx 2 at ctxIdxInc 4 after b1 = 1"
    );
    assert_eq!(
        record(|r| inter::mb_skip_flag(
            r,
            inter::MB_SKIP_B,
            true,
            avocet_core::entropy::nb::PartNb::Skip,
            avocet_core::entropy::nb::PartNb::Intra
        )),
        ctx_bins(&[(25, 1)]),
        "B slices' mb_skip_flag at ctxIdxOffset 24"
    );
}

#[test]
fn poc_lsb_covers_the_reorder_span() {
    for b in 1..=16u8 {
        let bits = log2_max_poc_lsb(b);
        assert!((4..=16).contains(&bits));
        // POC moves by up to 2 (b + 1) between reference pictures (8.2.1.1 recovers the MSB
        // when the step is under half the LSB range).
        assert!(2 * (u32::from(b) + 1) < (1 << bits) / 2, "{b} B pictures, {bits} bits");
    }
    assert_eq!(log2_max_poc_lsb(3), 6, "x264's 6 bits (spec 04 §2)");
}
