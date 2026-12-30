//! The residual of an inter macroblock with the levels that cost least (`trellis`): the 4x4 and
//! 8x8 paths of the luma. An 8x8 luma quadrant is kept only where its levels
//! gain more than the flags that announce them cost.

use super::Rd;
use super::block::{LAMBDA, block4, block8, quadrant_bits};
use crate::analysis::TransformSize;
use crate::analysis::block::{add16, residual, take4};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::luma8::{put8, take8};
use crate::analysis::state::{MbPixels, MbState};
use crate::intra::modes::block_origin;
use crate::transform::scale::scale8;
use crate::transform::scan::deinterleave;

/// Codes the luma of `src` against the prediction in `out.recon` with transform `size`; the head
/// names the macroblock's mode.
pub fn luma(rd: &Rd, src: &MbPixels, qp: u8, ap: &AnalysisParams, size: TransformSize, out: &mut MbState) {
    out.head.inter_8x8 = false;
    match size {
        TransformSize::T4x4 => luma4(rd, src, qp, ap, out),
        TransformSize::T8x8 => luma8(rd, src, qp, ap, out),
    }
}

fn luma4(rd: &Rd, src: &MbPixels, qp: u8, ap: &AnalysisParams, out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let mut map = [0u16; 16];
    let mut syn = rd.syntax(head);
    let mut cbp = 0;
    for b8 in 0..4 {
        let [none, some] = quadrant_bits(rd, &syn, cbp, b8);
        let (mut gain, mut flags) = (0, 0);
        for blk in 4 * b8..4 * b8 + 4 {
            let (x, y) = block_origin(blk);
            let res = residual(&take4(&src.y, 16, x, y), &take4(&recon.y, 16, x, y));
            let (c, empty) = block4(rd, blk, &syn, &res, qp, ap.max_level, &mut levels.luma[blk]);
            (gain, flags) = (gain + c.gain, flags + empty);
            map[blk] = c.map as u16;
            syn.luma_coded(blk, c.map.count_ones() as u8);
        }
        if gain <= u64::from(LAMBDA) * u64::from((flags + some).saturating_sub(none)) {
            map[4 * b8..4 * b8 + 4].fill(0);
            (4 * b8..4 * b8 + 4).for_each(|blk| syn.luma_coded(blk, 0));
            continue;
        }
        cbp |= 1 << b8;
        for blk in (4 * b8..4 * b8 + 4).filter(|&b| map[b] != 0) {
            let (x, y) = block_origin(blk);
            add16(&ap.kernels, &mut recon.y[16 * y + x..], 16, &levels.luma[blk], qp, None);
        }
    }
    head.map.luma = map;
}

fn luma8(rd: &Rd, src: &MbPixels, qp: u8, ap: &AnalysisParams, out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let scaling = scale8(qp);
    let mut map = [0u16; 16];
    let syn = rd.syntax(head);
    let mut cbp = 0;
    for b8 in 0..4 {
        let (pred, mut l) = (take8(&recon.y, b8), [0; 64]);
        let of_block = (&take8(&src.y, b8), &pred);
        let coded = block8(rd, quadrant_bits(rd, &syn, cbp, b8), of_block, qp, ap.max_level, &mut l).map;
        if coded == 0 {
            continue;
        }
        cbp |= 1 << b8;
        levels.luma.as_flattened_mut()[64 * b8..64 * b8 + 64].copy_from_slice(&l.map(|v| v as i16));
        map[4 * b8..4 * b8 + 4].copy_from_slice(&deinterleave(coded));
        put8(&mut recon.y, b8, &ap.kernels.dct8_recon(&pred, &l, &scaling));
    }
    head.inter_8x8 = cbp != 0;
    head.map.luma = map;
}
