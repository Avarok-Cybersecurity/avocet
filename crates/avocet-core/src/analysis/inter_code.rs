//! Residual coding of an inter macroblock against its motion-compensated prediction: sixteen
//! 4x4 luma blocks (8.5.12) and the chroma path, with the inter rounding offset. Blocks whose
//! only levels are a few isolated ±1 values cost more bits than they return in quality, so
//! they are dropped before reconstruction (a coefficient-cost threshold; not normative).
//! One kernel call transforms and quantises a plane set and says which blocks have levels;
//! everything after it visits only those. Under transform bypass the lossless path
//! (`lossless::inter`) codes the residual itself.

use super::block::add16;
use super::chroma::{self, ChromaQuant};
use super::decide::AnalysisParams;
use super::decision::TransformSize;
use super::inter8;
use super::state::{LevelMap, Levels, MbPixels, MbState};
use crate::kernels::BlockMask;
use crate::transform::quant::DeadZone;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, significant};

/// Cost of a ±1 level after `run` zeros in coding order; larger levels are never dropped.
pub(super) const RUN_COST: [u32; 16] = [3, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// An 8x8 luma quadrant (or a chroma component's AC) costing less than this is dropped;
/// all luma is dropped when the macroblock's total is below `MB_LIMIT`.
pub(super) const QUAD_LIMIT: u32 = 4;
pub(super) const MB_LIMIT: u32 = 6;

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

/// Whether `code` would produce no level at all, without constructing anything; when it
/// is true the constructed samples are the prediction itself. `levels` is overwritten with
/// what it had to quantise.
pub fn codes_nothing(
    src: &MbPixels,
    pred: &MbPixels,
    qp: u8,
    qpc: u8,
    ap: &AnalysisParams,
    levels: &mut Levels,
) -> bool {
    if ap.transform_bypass {
        // The levels are the residual itself.
        return src == pred;
    }
    let mask = ap
        .kernels
        .quant_luma(&mut levels.luma, &src.y, &pred.y, quant16(qp, DeadZone::Inter), false);
    mask.beyond_one == 0
        && luma_kept(&levels.luma, mask) == 0
        && chroma::codes_nothing(
            [&src.cb, &src.cr],
            [&pred.cb, &pred.cr],
            &ChromaQuant::new(qpc, ap, (DeadZone::Inter, chroma_limit(qp))),
            levels,
        )
}

/// Codes `src` against the prediction that `out.recon` holds, into `out`: its levels, their map
/// and, in the prediction's place, the constructed samples. The luma uses transform `size`
/// (`T4x4` under transform bypass, which has no other path).
pub fn code(src: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams, size: TransformSize, out: &mut MbState) {
    if ap.transform_bypass {
        assert!(size == TransformSize::T4x4, "transform bypass codes 4x4 blocks");
        let pred = out.recon.clone();
        return super::lossless::inter(src, &pred, out);
    }
    let k = &ap.kernels;
    let MbState {
        head, levels, recon, ..
    } = out;
    head.map = LevelMap::default();
    head.inter_8x8 = false;
    match size {
        TransformSize::T4x4 => {
            let mask = k.quant_luma(&mut levels.luma, &src.y, &recon.y, quant16(qp, DeadZone::Inter), false);
            for blk in bits(luma_kept(&levels.luma, mask)) {
                let coef = &levels.luma[blk];
                head.map.luma[blk] = significant(coef);
                let (xo, yo) = crate::intra::modes::block_origin(blk);
                let at = 16 * yo + xo;
                add16(k, &mut recon.y[at..], 16, coef, qp, None);
            }
        }
        TransformSize::T8x8 => {
            head.map.luma = inter8::code(k, &src.y, qp, ap.max_level, &mut levels.luma, &mut recon.y);
            head.inter_8x8 = head.map.luma != [0; 16];
        }
    }
    chroma::encode_pred(
        [&src.cb, &src.cr],
        &ChromaQuant::new(qpc, ap, (DeadZone::Inter, chroma_limit(qp))),
        out,
    );
}
