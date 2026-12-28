//! An intra macroblock by rate and distortion: Intra_16x16, Intra_4x4 and Intra_8x8 with the
//! modes their estimates choose, each coded whole.

use super::{Rd, chroma as rd_chroma, intra_code};
use crate::analysis::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, lambda};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{LumaMode, MbHead};
use crate::analysis::neighbours::Neighbours;
use crate::analysis::state::{MbState, SourceMb};
use crate::analysis::{chroma, luma4, luma8, luma16, search_limit};
use crate::intra::{chroma as chroma_pred, pred16x16};
use crate::transform::scale::chroma_qp;

/// Decides a macroblock of an I picture.
pub fn decide(rd: &Rd, nb: &Neighbours, src: &SourceMb, ap: &AnalysisParams, out: &mut MbState) {
    analyse(rd, nb, src, ap, luma16::choose(nb, &src.y, ap.metric, &ap.kernels), out);
}

/// Leaves the cheapest in `out` and returns its cost. `i16` is `luma16::choose`'s answer.
pub fn analyse(
    rd: &Rd,
    nb: &Neighbours,
    src: &SourceMb,
    ap: &AnalysisParams,
    i16: (u8, u32),
    out: &mut MbState,
) -> u64 {
    let (qp, k) = (nb.ctx.qp, &ap.kernels);
    let lam = lambda(qp);
    let csrc = [&src.cb, &src.cr];
    let cmode = chroma::choose(nb, csrc, lam, ap.metric, k);
    out.head = MbHead::new(LumaMode::I16x16 { mode: i16.0 }, cmode, qp);
    out.recon.cb = chroma_pred::predict(cmode, &chroma::edges(nb, 0));
    out.recon.cr = chroma_pred::predict(cmode, &chroma::edges(nb, 1));
    let pred = pred16x16::predict(i16.0, &luma16::edges(nb));
    intra_code::intra16(rd, &src.y, &pred, ap, out);
    rd_chroma::code(rd, src, qp, chroma_qp(qp, ap.chroma_qp_offset), ap, out);
    let mut best = rd.cost(src, out);
    let cost16 = i16.1 + lam * I16X16_MB_BITS;
    let limit = |bits: u32| search_limit(cost16.saturating_mul(125) / 100, false, lam * bits);
    let mut trial = out.clone();
    let mut take = |trial: &mut MbState, out: &mut MbState| {
        trial.head.map.luma_dc = 0;
        let cost = rd.cost(src, trial);
        if cost < best {
            best = cost;
            (out.head, out.recon.y, out.levels.luma) = (trial.head, trial.recon.y, trial.levels.luma);
        }
    };
    if ap.intra4x4 {
        let head = MbHead::new(LumaMode::I4x4 { modes: [0; 16] }, cmode, qp);
        let quantise = intra_code::intra4(rd, &head, ap.max_level);
        if let Some(i4) = luma4::encode_with(nb, &src.y, lam, ap.metric, k, limit(I4X4_MB_BITS), quantise) {
            trial.head.luma_mode = LumaMode::I4x4 { modes: i4.modes };
            (trial.levels.luma, trial.head.map.luma, trial.recon.y) = (i4.levels, i4.map, i4.recon);
            take(&mut trial, out);
        }
    }
    if ap.intra8x8 {
        let head = MbHead::new(LumaMode::I8x8 { modes: [0; 4] }, cmode, qp);
        let quantise = intra_code::intra8(rd, &head, ap.max_level);
        if let Some(i8) = luma8::encode_with(nb, &src.y, lam, ap.metric, k, limit(I8X8_MB_BITS), quantise) {
            trial.head.luma_mode = LumaMode::I8x8 { modes: i8.modes };
            (trial.levels.luma, trial.head.map.luma, trial.recon.y) = (i8.levels, i8.map, i8.recon);
            take(&mut trial, out);
        }
    }
    best
}
