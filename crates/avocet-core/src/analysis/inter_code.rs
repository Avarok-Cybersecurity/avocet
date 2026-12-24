//! Residual coding of an inter macroblock against its motion-compensated prediction: sixteen
//! 4x4 luma blocks (8.5.12) and the chroma path, with the inter rounding offset. Blocks whose
//! only levels are a few isolated ±1 values cost more bits than they return in quality, so
//! they are dropped before reconstruction (a coefficient-cost threshold; not normative).
//! Under transform bypass the lossless path (`lossless::inter`) codes the residual itself.

use super::block::{put4, reconstruct, residual_at, take4, to_scan, transform_quant_dz};
use super::chroma::{self, Chroma};
use super::decide::AnalysisParams;
use super::decision::MbPixels;
use crate::intra::modes::block_at;
use crate::transform::quant::DeadZone;

/// Cost of a ±1 level after `run` zeros in coding order; larger levels are never dropped.
const RUN_COST: [u32; 16] = [3, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const KEEP: u32 = 1 << 16;
/// An 8x8 luma quadrant (or a chroma component's AC) costing less than this is dropped;
/// all luma is dropped when the macroblock's total is below `MB_LIMIT`.
const QUAD_LIMIT: u32 = 4;
const MB_LIMIT: u32 = 6;

/// The coefficient cost of a block of levels in coding order.
pub fn block_cost(levels: &[i32]) -> u32 {
    let mut run = 0;
    let mut cost = 0;
    for &l in levels {
        match l.unsigned_abs() {
            0 => run += 1,
            1 => {
                cost += RUN_COST[run.min(15)];
                run = 0;
            }
            _ => return KEEP,
        }
    }
    cost
}

/// Whether the AC levels of one chroma component (raster, entry 0 unused) are worth dropping.
pub fn chroma_ac_is_noise(ac: &[[i32; 16]; 4]) -> bool {
    let total: u32 = ac.iter().map(|b| block_cost(&to_scan(b)[1..])).sum();
    total < QUAD_LIMIT
}

/// The coded residual and the constructed samples of an inter macroblock.
#[derive(Clone, Debug)]
pub struct InterCoded {
    /// Levels per luma4x4BlkIdx, zig-zag order.
    pub luma: [[i32; 16]; 16],
    pub chroma: Chroma,
    pub recon: MbPixels,
}

impl InterCoded {
    /// A macroblock with no level: its constructed samples are the prediction.
    pub fn nothing(pred: MbPixels) -> InterCoded {
        InterCoded {
            luma: [[0; 16]; 16],
            chroma: Chroma {
                mode: 0,
                dc_levels: [[0; 4]; 2],
                ac_levels: [[[0; 16]; 4]; 2],
                recon: [pred.cb, pred.cr],
            },
            recon: pred,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.luma.iter().flatten().all(|&l| l == 0)
            && self.chroma.dc_levels.iter().flatten().all(|&l| l == 0)
            && self.chroma.ac_levels.iter().flatten().flatten().all(|&l| l == 0)
    }
}

/// The levels of luma block `blk` (raster 4x4 order) against its prediction, zig-zag order.
fn block_levels(src: &MbPixels, pred: &MbPixels, blk: usize, qp: u8, max_level: i32) -> [i32; 16] {
    let (bx, by) = (4 * (blk % 4), 4 * (blk / 4));
    let res = residual_at(&src.y, &pred.y, 16, bx, by);
    to_scan(&transform_quant_dz(&res, qp, max_level, false, DeadZone::Inter).0)
}

/// Whether the decimation drops every quadrant, given each quadrant's coefficient cost.
fn drops(quad: &[u32; 4], q: usize) -> bool {
    quad[q] < QUAD_LIMIT || quad.iter().sum::<u32>() < MB_LIMIT
}

/// The luma levels of an inter macroblock (per luma4x4BlkIdx, zig-zag order), with the
/// coefficient-cost decimation applied.
fn luma_levels(src: &MbPixels, pred: &MbPixels, qp: u8, max_level: i32) -> [[i32; 16]; 16] {
    let mut luma = [[0i32; 16]; 16];
    for blk in 0..16 {
        luma[block_at(blk % 4, blk / 4)] = block_levels(src, pred, blk, qp, max_level);
    }
    let quad: [u32; 4] = core::array::from_fn(|q| (4 * q..4 * q + 4).map(|b| block_cost(&luma[b])).sum());
    for q in 0..4 {
        if drops(&quad, q) {
            luma[4 * q..4 * q + 4].iter_mut().for_each(|b| *b = [0; 16]);
        }
    }
    luma
}

/// Whether `code` would produce no level at all, without constructing anything; when it
/// is true the constructed samples are the prediction itself. Stops at the first block
/// whose cost the decimation always keeps.
pub fn codes_nothing(src: &MbPixels, pred: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams) -> bool {
    if ap.transform_bypass {
        return code(src, pred, qp, qpc, ap).is_empty();
    }
    let max_level = ap.max_level;
    let mut quad = [0u32; 4];
    for blk in 0..16 {
        let cost = block_cost(&block_levels(src, pred, blk, qp, max_level));
        if cost >= KEEP {
            return false;
        }
        quad[block_at(blk % 4, blk / 4) / 4] += cost;
    }
    (0..4).all(|q| drops(&quad, q))
        && chroma::codes_nothing([&src.cb, &src.cr], &[pred.cb, pred.cr], qpc, max_level, DeadZone::Inter)
}

pub fn code(src: &MbPixels, pred: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams) -> InterCoded {
    if ap.transform_bypass {
        return super::lossless::inter(src, pred);
    }
    let max_level = ap.max_level;
    let luma = luma_levels(src, pred, qp, max_level);
    let mut y = pred.y;
    for (blk, levels) in luma.iter().enumerate() {
        if levels.iter().any(|&l| l != 0) {
            let (xo, yo) = crate::intra::modes::block_origin(blk);
            let raster = crate::transform::scan::unscan(levels);
            put4(
                &mut y,
                16,
                xo,
                yo,
                &reconstruct(&raster, qp, false, &take4(&pred.y, 16, xo, yo)),
            );
        }
    }
    let ch = chroma::encode_pred([&src.cb, &src.cr], &[pred.cb, pred.cr], qpc, max_level, DeadZone::Inter);
    InterCoded {
        luma,
        recon: MbPixels {
            y,
            cb: ch.recon[0],
            cr: ch.recon[1],
        },
        chroma: ch,
    }
}
