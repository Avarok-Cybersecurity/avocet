//! Mode decision for one I macroblock: Intra_16x16 against Intra_4x4 and Intra_8x8 by
//! estimated cost, then chroma. Produces the decision record and the constructed samples
//! together. Lossless macroblocks take their own path (`lossless`).

use super::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, lambda};
use super::counts::LevelCounts;
use super::decision::{LumaMode, MbDecision, MbOutcome, MbPixels, SourceMb};
use super::neighbours::Neighbours;
use super::{chroma, lossless, luma4, luma8, luma16};
use crate::kernels::Kernels;
use crate::transform::scale::chroma_qp;

/// The analysis knobs, taken from `Params` once per encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisParams {
    pub intra4x4: bool,
    /// Intra_8x8 may be chosen (the 8x8 transform is on and the partition allowed).
    pub intra8x8: bool,
    pub chroma_qp_offset: i8,
    /// Largest level magnitude the entropy coder can represent.
    pub max_level: i32,
    /// TransformBypassModeFlag: qpprime_y_zero_transform_bypass_flag and QP′Y 0 (7.4.2.1.1).
    pub transform_bypass: bool,
    /// The block kernels (portable or native SIMD), chosen once per encoder.
    pub kernels: Kernels,
}

pub fn analyse_mb(nb: &Neighbours, src: &SourceMb, ap: &AnalysisParams) -> MbOutcome {
    if ap.transform_bypass {
        // The lossless path chooses by its own cost; the SATD choice would be discarded.
        return lossless::analyse(nb, src, ap.intra4x4, ap.intra8x8);
    }
    analyse_mb_with(nb, src, ap, luma16::choose(nb, &src.y, &ap.kernels))
}

/// `analyse_mb` with the Intra_16x16 choice (mode, SATD) already made by `luma16::choose`.
pub fn analyse_mb_with(nb: &Neighbours, src: &SourceMb, ap: &AnalysisParams, i16: (u8, u32)) -> MbOutcome {
    if ap.transform_bypass {
        return lossless::analyse(nb, src, ap.intra4x4, ap.intra8x8);
    }
    let qp = nb.ctx.qp;
    let lam = lambda(qp);
    let (mode16, satd16) = i16;
    let cost16 = satd16 + lam * I16X16_MB_BITS;
    // Each search stops once it cannot be chosen: Intra_4x4 needs cost4 < cost16, and
    // Intra_8x8 needs cost8 < cost16 and cost8 <= cost4.
    let i4 = ap
        .intra4x4
        .then(|| {
            luma4::encode(
                nb,
                &src.y,
                lam,
                ap.max_level,
                &ap.kernels,
                search_limit(cost16, false, lam * I4X4_MB_BITS),
            )
        })
        .flatten();
    let cost4 = i4.as_ref().map_or(u32::MAX, |i4| i4.cost + lam * I4X4_MB_BITS);
    let limit8 = search_limit(cost16, false, lam * I8X8_MB_BITS).min(search_limit(cost4, true, lam * I8X8_MB_BITS));
    let i8 = ap
        .intra8x8
        .then(|| luma8::encode(nb, &src.y, lam, ap.max_level, &ap.kernels, limit8))
        .flatten();
    let cost8 = i8.as_ref().map_or(u32::MAX, |i8| i8.cost + lam * I8X8_MB_BITS);
    let (luma_mode, luma_dc, luma, luma_counts, y) = match (i4, i8) {
        (_, Some(i8)) if cost8 < cost16 && cost8 <= cost4 => {
            let counts = LevelCounts::of_luma(&i8.levels);
            (LumaMode::I8x8 { modes: i8.modes }, [0; 16], i8.levels, counts, i8.recon)
        }
        (Some(i4), _) if cost4 < cost16 => {
            let counts = LevelCounts::of_luma(&i4.levels);
            (LumaMode::I4x4 { modes: i4.modes }, [0; 16], i4.levels, counts, i4.recon)
        }
        _ => {
            let i16 = luma16::encode(nb, &src.y, mode16, ap.max_level, &ap.kernels);
            (
                LumaMode::I16x16 { mode: mode16 },
                i16.dc_levels,
                i16.ac_levels,
                i16.ac_counts,
                i16.recon,
            )
        }
    };
    let csrc = [&src.cb, &src.cr];
    let cmode = chroma::choose(nb, csrc, lam, &ap.kernels);
    let ch = chroma::encode(
        nb,
        csrc,
        cmode,
        chroma_qp(qp, ap.chroma_qp_offset),
        ap.max_level,
        &ap.kernels,
    );
    let counts = LevelCounts {
        luma: luma_counts,
        chroma: ch.ac_counts,
        luma_dc: luma_dc != [0; 16],
        chroma_dc: ch.dc_coded(),
    };
    let decision = MbDecision {
        luma_mode,
        chroma_mode: cmode,
        qp,
        luma_dc,
        luma,
        chroma_dc: ch.dc_levels,
        chroma_ac: ch.ac_levels,
        counts,
    };
    MbOutcome {
        decision,
        recon: MbPixels {
            y,
            cb: ch.recon[0],
            cr: ch.recon[1],
        },
    }
}

/// The running cost at which an intra search stops: the least sum of block costs whose
/// macroblock cost (the sum plus `mb_bits`) can no longer be chosen against `bound`, which
/// the mode must stay below or, when it wins ties (`ties`), not exceed.
pub fn search_limit(bound: u32, ties: bool, mb_bits: u32) -> u32 {
    bound.saturating_add(u32::from(ties)).saturating_sub(mb_bits)
}
