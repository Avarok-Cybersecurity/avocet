//! The levels of one residual block that cost least (`trellis`), for each kind of block.

use super::Rd;
use super::trellis::{Chosen, Costs, STEP, choose};
use crate::analysis::block::residual;
use crate::entropy::cabac::ctxinc;
use crate::entropy::cabac::elements::CBP_LUMA;
use crate::entropy::cabac::residual::{BlockCtxs, COEFF_ABS_LEVEL_MINUS1_8X8, flags8};
use crate::entropy::{BlockCat, SyntaxCtx};
use crate::transform::quant::{DeadZone, quant4x4_params, quant8};
use crate::transform::scan::{ORDER4, ORDER8};
use crate::transform::{dct4, dct8};

/// What a bit is worth in squared quantiser steps: 0.85 2^((qp - 12) / 3) over the squared
/// step 2^((qp - 4) / 3), in the unit of `Costs::lambda`.
pub(super) const LAMBDA: u32 = 549;

/// `LAMBDA` where the levels are quantised at `qpc` but weighed at luma QP `qp`.
pub(super) fn chroma_lambda(qp: u8, qpc: u8) -> u32 {
    let less = u32::from(qp.saturating_sub(qpc));
    let third = [64, 81, 102][less as usize % 3];
    ((LAMBDA * third) << (less / 3)) >> 6
}

/// The levels of the coefficients `w`, `N` of them, into `out`, both in raster order: a 4x4
/// block's, without its DC in the AC categories, or a chroma DC block's. Position k is
/// quantised with the factor `mf(k)` and `shift`. Returns the levels chosen, by coding-order
/// position, and the bits that would say the block has none.
#[allow(clippy::too_many_arguments)]
pub(super) fn block<const N: usize>(
    rd: &Rd,
    cat: BlockCat,
    blk: u8,
    syn: &SyntaxCtx,
    w: &[i32],
    (mf, shift): (impl Fn(usize) -> u32, u32),
    lambda: u32,
    max_level: i32,
    out: &mut [i16],
) -> (Chosen, u32) {
    let skipped = usize::from(matches!(cat, BlockCat::LumaAc | BlockCat::ChromaAc { .. }));
    let at = |k: usize| if N == 4 { k } else { usize::from(ORDER4[k + skipped]) };
    let mags: [u32; N] =
        core::array::from_fn(|k| ((u64::from(w[at(k)].unsigned_abs()) * u64::from(mf(at(k)))) >> shift) as u32);
    let ctxs = BlockCtxs::of(cat);
    let flag = ctxs.coded + ctxinc::coded_block_flag(syn, cat, blk);
    let m = rd.meter();
    let empty = m.cost(flag, false);
    let costs = Costs {
        meter: m,
        flags: |i| ctxs.flags(i),
        abs: ctxs.abs,
        empty,
        coded: m.cost(flag, true),
        lambda,
    };
    let mut mag = [0u16; N];
    let c = choose(&costs, &mags, max_level as u32, &mut mag);
    out[skipped..].fill(0);
    for k in (0..N).filter(|k| c.map >> k & 1 != 0) {
        out[at(k)] = if w[at(k)] < 0 { -(mag[k] as i16) } else { mag[k] as i16 };
    }
    (
        Chosen {
            map: c.map << skipped,
            ..c
        },
        empty,
    )
}

/// The levels of the block of residual `res` with the 4x4 transform, and which are not zero.
/// `syn` knows the blocks before it.
pub(super) fn block4(
    rd: &Rd,
    blk: usize,
    syn: &SyntaxCtx,
    res: &[i32; 16],
    qp: u8,
    max_level: i32,
    out: &mut [i16; 16],
) -> (Chosen, u32) {
    let (mf, _, qbits) = quant4x4_params(qp, DeadZone::Inter);
    let quant = (|p: usize| mf[p], qbits - STEP.ilog2());
    block::<16>(
        rd,
        BlockCat::Luma4x4,
        blk as u8,
        syn,
        &dct4::forward4x4(res),
        quant,
        LAMBDA,
        max_level,
        out,
    )
}

/// The bits of coded_block_pattern's bin for quadrant `b8` after the bins `cbp`: 0, then 1.
pub(super) fn quadrant_bits(rd: &Rd, syn: &SyntaxCtx, cbp: u8, b8: usize) -> [u32; 2] {
    let ctx = CBP_LUMA + ctxinc::cbp_luma(syn, cbp, b8);
    [false, true].map(|bin| rd.meter().cost(ctx, bin))
}

/// The levels of an 8x8 block into `out` (raster order), and which are not zero by position;
/// `[empty, coded]` are the bits of its coded_block_pattern bin.
pub(super) fn block8(
    rd: &Rd,
    [empty, coded]: [u32; 2],
    (src, pred): (&[u8; 64], &[u8; 64]),
    qp: u8,
    max_level: i32,
    out: &mut [i32; 64],
) -> u64 {
    let q = quant8(qp, DeadZone::Inter, max_level);
    let w = dct8::forward8x8(&residual(src, pred));
    let mags: [u32; 64] = core::array::from_fn(|k| {
        let at = usize::from(ORDER8[k]);
        ((u64::from(w[at].unsigned_abs()) * u64::from(q.mf[at])) >> (q.qbits - STEP.ilog2())) as u32
    });
    let costs = Costs {
        meter: rd.meter(),
        flags: flags8,
        abs: COEFF_ABS_LEVEL_MINUS1_8X8,
        empty,
        coded,
        lambda: LAMBDA,
    };
    let mut mag = [0u16; 64];
    let c = choose(&costs, &mags, max_level as u32, &mut mag);
    for k in (0..64).filter(|k| c.map >> k & 1 != 0) {
        let at = usize::from(ORDER8[k]);
        out[at] = if w[at] < 0 {
            -i32::from(mag[k])
        } else {
            i32::from(mag[k])
        };
    }
    c.map
}
