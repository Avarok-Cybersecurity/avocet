//! The levels of one residual block that cost least (`trellis`), for each kind of block.

use super::Rd;
use super::rates::Rates;
use super::trellis::{Chosen, Costs, STEP, choose, may_have_level};
use crate::analysis::block::residual;
use crate::entropy::cabac::ctxinc;
use crate::entropy::cabac::elements::CBP_LUMA;
use crate::entropy::cabac::residual::BlockCtxs;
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

/// The magnitudes of the coefficients `w` in 1 / `STEP`. The products fit 32 bits: the factors are
/// below 2^14 and the coefficients, an Intra_16x16 DC block's included, below 2^17.
fn magnitudes(w: &[i32], (mf, shift): (&[u32], u32), out: &mut [u32]) {
    for ((out, &w), &mf) in out.iter_mut().zip(w).zip(mf) {
        *out = (w.unsigned_abs() * mf) >> shift;
    }
}

/// The positions of the set bits of `map`, from the lowest.
fn ones(mut map: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let k = (map != 0).then(|| map.trailing_zeros() as usize);
        map &= map.wrapping_sub(1);
        k
    })
}

/// The levels of the coefficients `w`, `N` of them, into `out`, both in raster order: a 4x4
/// block's, without its DC in the AC categories, or a chroma DC block's. `quant` is what
/// `magnitudes` takes. Returns the levels chosen, by coding-order position, and the bits that
/// would say the block has none.
#[allow(clippy::too_many_arguments)]
pub(super) fn block<const N: usize>(
    rd: &Rd,
    rates: &Rates<N>,
    cat: BlockCat,
    blk: u8,
    syn: &SyntaxCtx,
    w: &[i32],
    quant: (&[u32], u32),
    lambda: u32,
    max_level: i32,
    out: &mut [i16],
) -> (Chosen, u32) {
    rd.isa.run(
        #[inline(always)]
        || block_wide(rd, rates, cat, blk, syn, w, quant, lambda, max_level, out),
    )
}

/// `block`, compiled for the ISA (`Isa::run`).
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn block_wide<const N: usize>(
    rd: &Rd,
    rates: &Rates<N>,
    cat: BlockCat,
    blk: u8,
    syn: &SyntaxCtx,
    w: &[i32],
    quant: (&[u32], u32),
    lambda: u32,
    max_level: i32,
    out: &mut [i16],
) -> (Chosen, u32) {
    let skipped = usize::from(matches!(cat, BlockCat::LumaAc | BlockCat::ChromaAc { .. }));
    let at = |k: usize| if N == 4 { k } else { usize::from(ORDER4[k + skipped]) };
    let mut raster = [0u32; 16];
    magnitudes(w, quant, &mut raster);
    if skipped == 1 {
        raster[0] = 0;
    }
    let flag = BlockCtxs::of(cat).coded + ctxinc::coded_block_flag(syn, cat, blk);
    let m = rd.meter();
    let empty = m.cost(flag, false);
    out[skipped..].fill(0);
    if !raster.iter().fold(false, |any, &m| any | may_have_level(m)) {
        return (Chosen::default(), empty);
    }
    let mut may = 0;
    for k in 0..N {
        may |= u64::from(may_have_level(raster[at(k)])) << k;
    }
    let costs = Costs {
        rates,
        empty,
        coded: m.cost(flag, true),
        lambda,
    };
    let mut mag = [0u16; N];
    let c = choose(&costs, |k| raster[at(k)], may, max_level as u32, &mut mag);
    for k in ones(c.map) {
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
    let quant = (&mf[..], qbits - STEP.ilog2());
    block::<16>(
        rd,
        rd.rates().luma4(rd.meter()),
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

/// The levels of an 8x8 block into `out` (raster order), and the choice they are;
/// `[empty, coded]` are the bits of its coded_block_pattern bin.
pub(super) fn block8(
    rd: &Rd,
    bits: [u32; 2],
    blocks: (&[u8; 64], &[u8; 64]),
    qp: u8,
    max_level: i32,
    out: &mut [i32; 64],
) -> Chosen {
    rd.isa.run(
        #[inline(always)]
        || block8_wide(rd, bits, blocks, qp, max_level, out),
    )
}

/// `block8`, compiled for the ISA (`Isa::run`): the transform, the magnitudes and the choice.
#[inline(always)]
fn block8_wide(
    rd: &Rd,
    [empty, coded]: [u32; 2],
    (src, pred): (&[u8; 64], &[u8; 64]),
    qp: u8,
    max_level: i32,
    out: &mut [i32; 64],
) -> Chosen {
    let q = quant8(qp, DeadZone::Inter, max_level);
    let w = dct8::forward8x8(&residual(src, pred));
    let mut raster = [0u32; 64];
    magnitudes(&w, (&q.mf[..], q.qbits - STEP.ilog2()), &mut raster);
    if !raster.iter().fold(false, |any, &m| any | may_have_level(m)) {
        return Chosen::default();
    }
    let mag_at = |k: usize| raster[usize::from(ORDER8[k])];
    let mut may = 0;
    for k in 0..64 {
        may |= u64::from(may_have_level(mag_at(k))) << k;
    }
    let costs = Costs {
        rates: rd.rates().luma8(rd.meter()),
        empty,
        coded,
        lambda: LAMBDA,
    };
    let mut mag = [0u16; 64];
    let c = choose(&costs, mag_at, may, max_level as u32, &mut mag);
    for k in ones(c.map) {
        let at = usize::from(ORDER8[k]);
        out[at] = if w[at] < 0 {
            -i32::from(mag[k])
        } else {
            i32::from(mag[k])
        };
    }
    c
}
