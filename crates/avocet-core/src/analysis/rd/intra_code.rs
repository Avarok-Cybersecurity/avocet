//! The luma levels of an intra macroblock that cost least, block by block.

use super::Rd;
use super::block::{LAMBDA, block, block4, block8, quadrant_bits};
use super::trellis::STEP;
use crate::analysis::block::{residual, take4};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::MbHead;
use crate::analysis::luma16;
use crate::analysis::state::{LevelMap, MbState};
use crate::entropy::BlockCat;
use crate::intra::modes::block_origin;
use crate::transform::quant::{DeadZone, MF, quant4x4_params};
use crate::transform::{dct4, hadamard};

/// The quantiser of an Intra_4x4 macroblock's blocks, in order (`luma4::encode_with`).
pub fn intra4<'a>(rd: &'a Rd<'a>, head: &'a MbHead, max_level: i32) -> impl FnMut(usize, &[i32; 16]) -> [i16; 16] + 'a {
    let mut syn = rd.syntax(head);
    move |blk, res| {
        let mut out = [0; 16];
        let (c, _) = block4(rd, blk, &syn, res, head.qp, max_level, &mut out);
        syn.luma_coded(blk, c.map.count_ones() as u8);
        out
    }
}

/// The same of an Intra_8x8 macroblock (`luma8::encode_with`).
pub fn intra8<'a>(
    rd: &'a Rd<'a>,
    head: &'a MbHead,
    max_level: i32,
) -> impl FnMut(usize, &[u8; 64], &[u8; 64]) -> [i32; 64] + 'a {
    let syn = rd.syntax(head);
    let mut cbp = 0;
    move |b8, src, pred| {
        let mut out = [0; 64];
        let map = block8(
            rd,
            quadrant_bits(rd, &syn, cbp, b8),
            (src, pred),
            head.qp,
            max_level,
            &mut out,
        )
        .map;
        cbp |= u8::from(map != 0) << b8;
        out
    }
}

/// Codes the luma of an Intra_16x16 macroblock, whose head `out` has, against `pred`: its AC
/// blocks are coded all or none (7.4.5).
pub fn intra16(rd: &Rd, src: &[u8; 256], pred: &[u8; 256], ap: &AnalysisParams, out: &mut MbState) {
    let MbState { head, levels, .. } = out;
    let qp = head.qp;
    let (mf, _, qbits) = quant4x4_params(qp, DeadZone::Intra);
    let shift = qbits - STEP.ilog2();
    let (mut map, mut dc) = (LevelMap::default(), [0; 16]);
    let mut syn = rd.syntax(head);
    let (mut gain, mut flags) = (0, 0);
    for blk in 0..16 {
        let (x, y) = block_origin(blk);
        let w = dct4::forward4x4(&residual(&take4(src, 16, x, y), &take4(pred, 16, x, y)));
        dc[y + x / 4] = w[0];
        let quant = (&mf[..], shift);
        let (c, empty) = block::<15>(
            rd,
            rd.rates().luma_ac(rd.meter()),
            BlockCat::LumaAc,
            blk as u8,
            &syn,
            &w,
            quant,
            LAMBDA,
            ap.max_level,
            &mut levels.luma[blk],
        );
        syn.luma_coded(blk, c.map.count_ones() as u8);
        map.luma[blk] = c.map as u16;
        (gain, flags) = (gain + c.gain, flags + empty);
    }
    if gain <= u64::from(LAMBDA) * u64::from(flags) {
        map.luma = [0; 16];
    }
    let quant = (&[MF[usize::from(qp % 6)][0] as u32; 16][..], shift + 1);
    let (c, _) = block::<16>(
        rd,
        rd.rates().luma_dc(rd.meter()),
        BlockCat::LumaDc,
        0,
        &syn,
        &hadamard::forward_luma_dc(&dc),
        quant,
        LAMBDA,
        ap.max_level,
        &mut levels.luma_dc,
    );
    map.luma_dc = c.map as u16;
    head.map = map;
    luma16::construct(pred, qp, &ap.kernels, out);
}
