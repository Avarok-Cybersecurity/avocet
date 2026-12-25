//! Residual coding of an inter macroblock against its motion-compensated prediction: sixteen
//! 4x4 luma blocks (8.5.12) and the chroma path, with the inter rounding offset. Blocks whose
//! only levels are a few isolated ±1 values cost more bits than they return in quality, so
//! they are dropped before reconstruction (a coefficient-cost threshold; not normative).
//! One kernel call transforms and quantises a plane set and says which blocks have levels;
//! everything after it visits only those. Under transform bypass the lossless path
//! (`lossless::inter`) codes the residual itself.

use super::block::reconstruct16;
use super::chroma::{self, Chroma};
use super::counts::LevelCounts;
use super::decide::AnalysisParams;
use super::decision::MbPixels;
use crate::kernels::BlockMask;
use crate::transform::quant::DeadZone;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, scan_into, significant};

/// Cost of a ±1 level after `run` zeros in coding order; larger levels are never dropped.
const RUN_COST: [u32; 16] = [3, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// An 8x8 luma quadrant (or a chroma component's AC) costing less than this is dropped;
/// all luma is dropped when the macroblock's total is below `MB_LIMIT`.
const QUAD_LIMIT: u32 = 4;
const MB_LIMIT: u32 = 6;

/// A chroma component of an inter macroblock whose residual energy (sum of squared
/// differences) is below this many sixteenths of the luma lambda squared codes nothing: at
/// high QP, where the chroma QP saturates (39 at QP 51), chroma levels otherwise cost more
/// bits than the luma lambda pays for them. Measured on five clips at ultrafast to veryfast:
/// 8 changes nothing measurable, 16 costs chroma quality (PSNR-U/V) more than it saves.
pub const CHROMA_ENERGY_LAMBDA2_X16: u32 = 12;

/// `CHROMA_ENERGY_LAMBDA2_X16` at luma QP `qp`.
pub fn chroma_limit(qp: u8) -> u32 {
    let l = super::cost::lambda(qp);
    CHROMA_ENERGY_LAMBDA2_X16 * l * l / 16
}

/// The coefficient cost of a block whose levels are all ±1, at the coding-order positions
/// set in `sig`.
pub fn ones_cost(sig: u16) -> u32 {
    let mut left = u32::from(sig);
    let mut cost = 0;
    while left != 0 {
        let run = left.trailing_zeros();
        cost += RUN_COST[run as usize & 15];
        left >>= run + 1;
    }
    cost
}

/// The AC blocks of chroma component `c` worth coding, as the mask bits of its four blocks
/// (`avocet_simd::QuantChromaFn`): all that have a level, or none when they cost too little.
pub fn chroma_ac_kept(coef: &[[i16; 16]; 8], mask: BlockMask, c: usize) -> u16 {
    let of = 0xF << (4 * c);
    let blocks = mask.nonzero & of;
    // Entry 0 of a block is its DC coefficient: the scan of the AC levels starts after it.
    let cost = |b: usize| ones_cost(significant(&coef[b]) >> 1);
    if mask.beyond_one & of != 0 || bits(blocks).map(cost).sum::<u32>() >= QUAD_LIMIT {
        blocks
    } else {
        0
    }
}

/// The luma blocks worth coding: those that have a level, in the quadrants the decimation
/// keeps. A level beyond ±1 keeps its quadrant whatever the others cost.
pub fn luma_kept(coef: &[[i16; 16]; 16], mask: BlockMask) -> u16 {
    if mask.nonzero == 0 {
        return 0;
    }
    let cost: [u32; 4] = core::array::from_fn(|q| {
        let of = 0xF << (4 * q);
        if mask.beyond_one & of != 0 {
            return MB_LIMIT;
        }
        bits(mask.nonzero & of).map(|b| ones_cost(significant(&coef[b]))).sum()
    });
    if cost.iter().sum::<u32>() < MB_LIMIT {
        return 0;
    }
    (0..4)
        .filter(|&q| cost[q] >= QUAD_LIMIT)
        .fold(0, |kept, q| kept | mask.nonzero & 0xF << (4 * q))
}

/// The coded residual and the constructed samples of an inter macroblock.
#[derive(Clone, Debug)]
pub struct InterCoded {
    /// Levels per luma4x4BlkIdx, zig-zag order.
    pub luma: [[i32; 16]; 16],
    pub chroma: Chroma,
    pub recon: MbPixels,
    pub counts: LevelCounts,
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
                ac_counts: [[0; 4]; 2],
                recon: [pred.cb, pred.cr],
            },
            recon: pred,
            counts: LevelCounts::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }
}

/// Whether `code` would produce no level at all, without constructing anything; when it
/// is true the constructed samples are the prediction itself.
pub fn codes_nothing(src: &MbPixels, pred: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams) -> bool {
    if ap.transform_bypass {
        return code(src, pred, qp, qpc, ap).is_empty();
    }
    let mut coef = [[0i16; 16]; 16];
    let mask = ap
        .kernels
        .quant_luma(&mut coef, &src.y, &pred.y, quant16(qp, DeadZone::Inter), false);
    mask.beyond_one == 0
        && luma_kept(&coef, mask) == 0
        && chroma::codes_nothing(
            [&src.cb, &src.cr],
            [&pred.cb, &pred.cr],
            qpc,
            ap.max_level,
            (DeadZone::Inter, chroma_limit(qp)),
            &ap.kernels,
        )
}

pub fn code(src: &MbPixels, pred: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams) -> InterCoded {
    if ap.transform_bypass {
        return super::lossless::inter(src, pred);
    }
    let k = &ap.kernels;
    let mut coef = [[0i16; 16]; 16];
    let mask = k.quant_luma(&mut coef, &src.y, &pred.y, quant16(qp, DeadZone::Inter), false);
    let mut luma = [[0i32; 16]; 16];
    let mut counts = LevelCounts::default();
    let mut y = pred.y;
    for blk in bits(luma_kept(&coef, mask)) {
        let sig = significant(&coef[blk]);
        scan_into(&mut luma[blk], &coef[blk], sig);
        counts.luma[blk] = sig.count_ones() as u8;
        let (xo, yo) = crate::intra::modes::block_origin(blk);
        let at = 16 * yo + xo;
        reconstruct16(k, &mut y[at..], &pred.y[at..], 16, &coef[blk], qp, None);
    }
    let ch = chroma::encode_pred(
        [&src.cb, &src.cr],
        [&pred.cb, &pred.cr],
        qpc,
        ap.max_level,
        (DeadZone::Inter, chroma_limit(qp)),
        k,
    );
    counts.chroma = ch.ac_counts;
    counts.chroma_dc = ch.dc_coded();
    InterCoded {
        luma,
        recon: MbPixels {
            y,
            cb: ch.recon[0],
            cr: ch.recon[1],
        },
        chroma: ch,
        counts,
    }
}
