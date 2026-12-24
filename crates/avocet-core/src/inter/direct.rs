//! Spatial direct prediction (8.4.1.2.2) of B_Skip and B_Direct_16x16 frame macroblocks with
//! direct_8x8_inference_flag 1: one reference index per list from the neighbours A, B and C
//! of the macroblock (MinPositive), one predicted vector per list (8.4.1.3, 16x16), and per
//! 8x8 quadrant the zero vector where the co-located block of RefPicList1[0] barely moves.

use super::mvpred::{MotionNb, neighbours, predict};
use super::{BiMotion, BlockMotion, Mv, Partition};

/// MinPositive (8-188): the smaller of two indices when both are non-negative, else the larger.
pub fn min_positive(x: i8, y: i8) -> i8 {
    if x >= 0 && y >= 0 { x.min(y) } else { x.max(y) }
}

/// colZeroFlag (8.4.1.2.2): RefPicList1[0] is a short-term picture (always, here) and the
/// co-located block predicts from its own reference index 0 with both vector components in
/// -1..=1. An intra co-located block has refIdxCol -1 (8.4.1.2.1).
pub fn col_zero(col: BlockMotion) -> bool {
    col.ref_idx == 0 && (-1..=1).contains(&col.mv.x) && (-1..=1).contains(&col.mv.y)
}

/// The motion of the four 8x8 quadrants (raster order) of a spatial-direct macroblock:
/// `nb` the neighbouring motion of list 0 and list 1, `col` the co-located corner blocks
/// (luma4x4BlkIdx 0, 5, 10, 15) of RefPicList1[0].
pub fn spatial(nb: [&MotionNb; 2], col: &[BlockMotion; 4]) -> [BiMotion; 4] {
    let cur = [BlockMotion::INTRA; 16];
    let whole = Partition::P16x16.rect(0);
    let ref_idx = nb.map(|n| {
        let [a, b, c] = neighbours(n, &cur, whole).map(|m| m.map_or(-1, |m| m.ref_idx));
        min_positive(a, min_positive(b, c))
    });
    let zero = ref_idx.iter().all(|&r| r < 0);
    let ref_idx = if zero { [0, 0] } else { ref_idx };
    let mvp: [Mv; 2] = core::array::from_fn(|x| {
        if zero || ref_idx[x] < 0 {
            Mv::ZERO
        } else {
            predict(nb[x], &cur, Partition::P16x16, 0, ref_idx[x])
        }
    });
    core::array::from_fn(|q| {
        let motion = |x: usize| match ref_idx[x] {
            r if r < 0 => BlockMotion::INTRA,
            0 if col_zero(col[q]) => BlockMotion {
                ref_idx: 0,
                mv: Mv::ZERO,
            },
            r => BlockMotion { ref_idx: r, mv: mvp[x] },
        };
        BiMotion {
            l0: motion(0),
            l1: motion(1),
        }
    })
}
