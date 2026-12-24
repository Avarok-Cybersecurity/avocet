//! Luma motion vector prediction (8.4.1.3) with the neighbouring partitions of 6.4.11.7 and
//! 8.4.1.3.2, for frame macroblocks of a P slice.
//!
//! Motion is kept per 4x4 block, so the partition containing a neighbouring location is the
//! 4x4 block containing it. Inside the current macroblock only partitions coded earlier are
//! ever addressed by the partitionings used here (16x16, 16x8, 8x16, 8x8), so the blocks of
//! `cur` that a prediction reads are always already decided.

use super::{BlockMotion, Mv, PartRect, Partition};

/// The motion of the 4x4 blocks around the current macroblock. `None`: the macroblock
/// holding them is not available (6.4.12); an intra block is `Some(BlockMotion::INTRA)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionNb {
    /// Column 3 of macroblock A, by block row.
    pub left: [Option<BlockMotion>; 4],
    /// Row 3 of macroblock B, by block column.
    pub top: [Option<BlockMotion>; 4],
    /// Block (0, 3) of macroblock C.
    pub top_right: Option<BlockMotion>,
    /// Block (3, 3) of macroblock D.
    pub top_left: Option<BlockMotion>,
}

/// The motion of the block at (bx, by) in 4x4 units relative to the current macroblock
/// (-1..=4 on each axis), or `None` when not available.
fn block_at(nb: &MotionNb, cur: &[BlockMotion; 16], bx: isize, by: isize) -> Option<BlockMotion> {
    match (bx, by) {
        (0..=3, 0..=3) => Some(cur[4 * by as usize + bx as usize]),
        (-1, -1) => nb.top_left,
        (-1, 0..=3) => nb.left[by as usize],
        (0..=3, -1) => nb.top[bx as usize],
        (4, -1) => nb.top_right,
        _ => None,
    }
}

/// Neighbours A, B and C of a partition (C replaced by D when unavailable, 8-214..8-216).
pub fn neighbours(nb: &MotionNb, cur: &[BlockMotion; 16], r: PartRect) -> [Option<BlockMotion>; 3] {
    let (x, y, w) = (r.x as isize, r.y as isize, r.w as isize);
    let a = block_at(nb, cur, x - 1, y);
    let b = block_at(nb, cur, x, y - 1);
    let c = block_at(nb, cur, x + w, y - 1).or_else(|| block_at(nb, cur, x - 1, y - 1));
    [a, b, c]
}

fn median(a: i16, b: i16, c: i16) -> i16 {
    a.max(b).min(a.min(b).max(c))
}

/// 8.4.1.3.1 on neighbours whose availability is still known.
pub fn median_prediction(n: [Option<BlockMotion>; 3], ref_idx: i8) -> Mv {
    let get = |m: Option<BlockMotion>| m.unwrap_or(BlockMotion::INTRA);
    let [a, mut b, mut c] = n.map(get);
    if n[1].is_none() && n[2].is_none() && n[0].is_some() {
        (b, c) = (a, a);
    }
    let same: [bool; 3] = [a, b, c].map(|m| m.ref_idx == ref_idx);
    match same {
        [true, false, false] => a.mv,
        [false, true, false] => b.mv,
        [false, false, true] => c.mv,
        _ => Mv::new(median(a.mv.x, b.mv.x, c.mv.x), median(a.mv.y, b.mv.y, c.mv.y)),
    }
}

/// mvpL0 of partition `idx` of `part` with reference index `ref_idx` (8.4.1.3).
pub fn predict(nb: &MotionNb, cur: &[BlockMotion; 16], part: Partition, idx: usize, ref_idx: i8) -> Mv {
    let n = neighbours(nb, cur, part.rect(idx));
    let refs = n.map(|m| m.unwrap_or(BlockMotion::INTRA));
    let directional = match (part, idx) {
        (Partition::P16x8, 0) => Some(1),
        (Partition::P16x8, _) => Some(0),
        (Partition::P8x16, 0) => Some(0),
        (Partition::P8x16, _) => Some(2),
        _ => None,
    };
    match directional {
        Some(k) if refs[k].ref_idx == ref_idx => refs[k].mv,
        _ => median_prediction(n, ref_idx),
    }
}
