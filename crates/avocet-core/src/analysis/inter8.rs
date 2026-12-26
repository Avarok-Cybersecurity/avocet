//! The luma of an inter macroblock with the 8x8 transform (8.5.13): four 8x8 blocks, each kept
//! or dropped by the same coefficient cost as the 4x4 path's quadrants (`inter_code`).

use super::block::{construct, residual};
use super::inter_code::{MB_LIMIT, QUAD_LIMIT, RUN_COST};
use super::luma8::{put8, take8};
use super::state::level16;
use crate::transform::quant::{self, DeadZone};
use crate::transform::{dct8, scale, scan};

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
pub fn code(src: &[u8; 256], qp: u8, max_level: i32, levels: &mut [[i16; 16]; 16], y: &mut [u8; 256]) -> [u16; 16] {
    let blocks: [([i32; 64], [u16; 4], u32); 4] = core::array::from_fn(|b8| {
        let w = dct8::forward8x8(&residual(&take8(src, b8), &take8(y, b8)));
        let l = quant::quant8x8_dz(&w, qp, max_level, DeadZone::Inter);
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
        let r = dct8::inverse8x8(&scale::scale8x8(l, qp));
        let block = construct(&take8(y, b8), &r);
        put8(y, b8, &block);
    }
    map
}
