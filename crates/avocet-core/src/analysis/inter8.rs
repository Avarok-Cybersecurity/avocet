//! The luma of an inter macroblock with the 8x8 transform (8.5.13): four 8x8 blocks, each kept
//! or dropped by the same coefficient cost as the 4x4 path's quadrants (`inter_code`); and the
//! choice between the two transforms.

use super::decision::TransformSize;
use super::inter_code::{MB_LIMIT, QUAD_LIMIT, RUN_COST};
use super::luma8::{put8, take8};
use super::state::level16;
use crate::kernels::Kernels;
use crate::transform::quant::{DeadZone, quant8};
use crate::transform::{scale::scale8, scan};

/// One butterfly stage of the 8-point Hadamard transform on a row: lanes with bit `bit` clear
/// take `x[k] + x[k ^ bit]`, the others `x[k ^ bit] - x[k]`. Fixed lane permutations, as in
/// `kernels::satd`, so that the row stays in one vector register.
#[inline(always)]
fn butterfly(x: &[i16; 8], bit: usize) -> [i16; 8] {
    core::array::from_fn(|k| {
        if k & bit == 0 {
            x[k] + x[k ^ bit]
        } else {
            x[k ^ bit] - x[k]
        }
    })
}

/// The sum of absolute 8x8 Hadamard coefficients of one 8x8 block's residual. The vertical
/// stages run lane-wise across the rows, the horizontal ones within each row; for the last,
/// |a + b| + |a - b| = 2 max(|a|, |b|). Coefficients stay within ±64 * 255, which i16 holds.
#[inline(always)]
fn block_sum(s: &[u8; 64], p: &[u8; 64]) -> u32 {
    let mut e: [[i16; 8]; 8] =
        core::array::from_fn(|r| core::array::from_fn(|c| i16::from(s[8 * r + c]) - i16::from(p[8 * r + c])));
    for h in [1, 2, 4] {
        let x = e;
        for (r, row) in e.iter_mut().enumerate() {
            *row = core::array::from_fn(|c| {
                if r & h == 0 {
                    x[r][c] + x[r ^ h][c]
                } else {
                    x[r ^ h][c] - x[r][c]
                }
            });
        }
    }
    let mut sum = 0;
    for row in &e {
        let y = butterfly(&butterfly(row, 1), 2);
        let (lo, hi) = y.split_at(4);
        sum += lo
            .iter()
            .zip(hi)
            .map(|(a, b)| 2 * u32::from(a.unsigned_abs().max(b.unsigned_abs())))
            .sum::<u32>();
    }
    sum
}

/// The sum of absolute 8x8 Hadamard coefficients of the residual `src - pred`, over the four
/// 8x8 blocks of a macroblock: the portable form of the `hadamard8_sum` slot.
pub fn hadamard8_sum(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    (0..4).map(|b8| block_sum(&take8(src, b8), &take8(pred, b8))).sum()
}

/// The transform of an inter macroblock's luma: the one whose Hadamard coefficients of the
/// residual sum smaller, scaled to orthonormal (an n-point transform's are n times them),
/// 4x4 on a tie. `satd` gives the 4x4 sum halved, so 8x8 wins when its sum is under
/// four times that. Not normative.
pub fn choose_transform(k: &Kernels, src: &[u8; 256], pred: &[u8; 256]) -> TransformSize {
    if k.hadamard8_sum(src, pred) < 4 * k.satd(src, 16, pred, 16, 16, 16) {
        TransformSize::T8x8
    } else {
        TransformSize::T4x4
    }
}

/// The coefficient cost of a block whose levels are all ±1 at the coding-order positions set
/// in `sig`: a run of zeros costs as one a quarter as long in a 4x4 block, whose scan covers
/// the same frequencies in a quarter of the positions.
fn ones_cost8(sig: u64) -> u32 {
    let (mut left, mut cost) = (sig, 0);
    while left != 0 {
        let run = left.trailing_zeros();
        cost += RUN_COST[run as usize / 4];
        left = left >> run >> 1;
    }
    cost
}

/// Codes `src` against the prediction in `y`: the levels into `levels` (as `Levels::luma` holds
/// 8x8 blocks), the constructed samples into `y`; returns which levels are not zero, as
/// `LevelMap::luma` does.
pub fn code(
    k: &Kernels,
    src: &[u8; 256],
    qp: u8,
    max_level: i32,
    levels: &mut [[i16; 16]; 16],
    y: &mut [u8; 256],
) -> [u16; 16] {
    let (q, scaling) = (quant8(qp, DeadZone::Inter, max_level), scale8(qp));
    let blocks: [([i32; 64], [u16; 4], u32); 4] = core::array::from_fn(|b8| {
        let l = k.dct8_quant(&take8(src, b8), &take8(y, b8), &q);
        let sig = scan::significant8(&l.map(level16));
        let cost = if l.iter().any(|v| v.unsigned_abs() > 1) {
            MB_LIMIT
        } else {
            ones_cost8(scan::interleave(sig))
        };
        (l, sig, cost)
    });
    let mut map = [0; 16];
    if blocks.iter().map(|b| b.2).sum::<u32>() < MB_LIMIT {
        return map;
    }
    for (b8, (l, sig, _)) in blocks.iter().enumerate().filter(|(_, b)| b.2 >= QUAD_LIMIT) {
        levels.as_flattened_mut()[64 * b8..64 * b8 + 64].copy_from_slice(&l.map(level16));
        map[4 * b8..4 * b8 + 4].copy_from_slice(sig);
        let block = k.dct8_recon(&take8(y, b8), l, &scaling);
        put8(y, b8, &block);
    }
    map
}
