//! Mode decision for one I macroblock: Intra_16x16 against Intra_4x4 and Intra_8x8 by
//! estimated cost, then chroma. Leaves the decision, its levels and the constructed samples
//! in the caller's `MbState`. Lossless macroblocks take their own path (`lossless`).

use super::chroma::ChromaQuant;
use super::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, lambda};
use super::decision::{LumaMode, MbHead, TransformSize};
use super::neighbours::Neighbours;
use super::state::{MbState, SourceMb};
use super::{chroma, lossless, luma4, luma8, luma16};
use crate::kernels::Kernels;
use crate::params::Metric;
use crate::transform::quant::DeadZone;
use crate::transform::scale::chroma_qp;

/// The analysis knobs, taken from `Params` once per encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisParams {
    pub intra4x4: bool,
    /// transform_8x8_mode_flag: macroblocks may use the 8x8 transform.
    pub transform_8x8_mode: bool,
    /// Intra_8x8 may be chosen (the 8x8 transform is on and the partition allowed).
    pub intra8x8: bool,
    /// Whether the intra macroblocks of P and B pictures may choose Intra_4x4 and Intra_8x8
    /// too (with `intra4x4` and `intra8x8`).
    pub intra_nxn_inter: bool,
    /// How decisions measure distortion.
    pub metric: Metric,
    pub chroma_qp_offset: i8,
    /// Largest level magnitude the entropy coder can represent.
    pub max_level: i32,
    /// TransformBypassModeFlag: qpprime_y_zero_transform_bypass_flag and QP′Y 0 (7.4.2.1.1).
    pub transform_bypass: bool,
    /// The block kernels (portable or native SIMD), chosen once per encoder.
    pub kernels: Kernels,
}

impl AnalysisParams {
    /// The knobs an intra macroblock of a P or B picture is decided with.
    pub fn in_inter_picture(&self) -> AnalysisParams {
        AnalysisParams {
            intra4x4: self.intra4x4 && self.intra_nxn_inter,
            intra8x8: self.intra8x8 && self.intra_nxn_inter,
            ..*self
        }
    }
}

/// The luma transform of each of k inter macroblocks, from its source and predicted luma.
/// `may_8x8[i]` is `TransformSize::may_be_8x8` of macroblock i; where it is false the answer
/// is `T4x4`. Every macroblock uses the 4x4 transform.
pub fn inter_transforms(
    _src: &[&[u8; 256]],
    _pred: &[&[u8; 256]],
    _qp: &[u8],
    _may_8x8: &[bool],
    _ap: &AnalysisParams,
    out: &mut [TransformSize],
) {
    out.fill(TransformSize::T4x4);
}

/// `inter_transforms` of the one macroblock of mode `mode` that `out.recon` predicts.
pub(super) fn inter_transform(
    mode: &LumaMode,
    src: &SourceMb,
    qp: u8,
    ap: &AnalysisParams,
    out: &MbState,
) -> TransformSize {
    let mut size = [TransformSize::T4x4];
    let may = TransformSize::may_be_8x8(mode, ap);
    inter_transforms(&[&src.y], &[&out.recon.y], &[qp], &[may], ap, &mut size);
    size[0]
}

pub fn analyse_mb(nb: &Neighbours, src: &SourceMb, ap: &AnalysisParams, out: &mut MbState) {
    if ap.transform_bypass {
        // The lossless path chooses by its own cost; the SATD choice would be discarded.
        return lossless::analyse(nb, src, ap.intra4x4, ap.intra8x8, out);
    }
    analyse_mb_with(nb, src, ap, luma16::choose(nb, &src.y, ap.metric, &ap.kernels), out);
}

/// `analyse_mb` with the Intra_16x16 choice (mode, SATD) already made by `luma16::choose`.
pub fn analyse_mb_with(nb: &Neighbours, src: &SourceMb, ap: &AnalysisParams, i16: (u8, u32), out: &mut MbState) {
    analyse_mb_below(nb, src, ap, i16, u32::MAX, out);
}

/// `analyse_mb_with` if the cheapest intra mode costs less than `bound` (each search stops once
/// it cannot get below it); otherwise false, and `out` is left as it was.
pub fn analyse_mb_below(
    nb: &Neighbours,
    src: &SourceMb,
    ap: &AnalysisParams,
    i16: (u8, u32),
    bound: u32,
    out: &mut MbState,
) -> bool {
    if ap.transform_bypass {
        lossless::analyse(nb, src, ap.intra4x4, ap.intra8x8, out);
        return true;
    }
    let qp = nb.ctx.qp;
    let lam = lambda(qp);
    let (mode16, satd16) = i16;
    let cost16 = satd16 + lam * I16X16_MB_BITS;
    let below = cost16.min(bound);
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
                ap.metric,
                &ap.kernels,
                search_limit(below, false, lam * I4X4_MB_BITS),
            )
        })
        .flatten();
    let cost4 = i4.as_ref().map_or(u32::MAX, |i4| i4.cost + lam * I4X4_MB_BITS);
    let limit8 = search_limit(below, false, lam * I8X8_MB_BITS).min(search_limit(cost4, true, lam * I8X8_MB_BITS));
    let i8 = ap
        .intra8x8
        .then(|| luma8::encode(nb, &src.y, lam, ap.max_level, ap.metric, &ap.kernels, limit8))
        .flatten();
    let cost8 = i8.as_ref().map_or(u32::MAX, |i8| i8.cost + lam * I8X8_MB_BITS);
    if cost16.min(cost4).min(cost8) >= bound {
        return false;
    }
    let csrc = [&src.cb, &src.cr];
    let cmode = chroma::choose(nb, csrc, lam, ap.metric, &ap.kernels);
    let qpc = chroma_qp(qp, ap.chroma_qp_offset);
    out.head = MbHead::new(LumaMode::I16x16 { mode: mode16 }, cmode, qp);
    match (i4, i8) {
        (_, Some(i8)) if cost8 < cost16 && cost8 <= cost4 => {
            out.head.luma_mode = LumaMode::I8x8 { modes: i8.modes };
            (out.levels.luma, out.head.map.luma, out.recon.y) = (i8.levels, i8.map, i8.recon);
        }
        (Some(i4), _) if cost4 < cost16 => {
            out.head.luma_mode = LumaMode::I4x4 { modes: i4.modes };
            (out.levels.luma, out.head.map.luma, out.recon.y) = (i4.levels, i4.map, i4.recon);
        }
        _ => luma16::encode(nb, &src.y, mode16, ap.max_level, &ap.kernels, out),
    }
    chroma::encode(nb, csrc, cmode, &ChromaQuant::new(qpc, ap, (DeadZone::Intra, 0)), out);
    true
}

/// The running cost at which an intra search stops: the least sum of block costs whose
/// macroblock cost (the sum plus `mb_bits`) can no longer be chosen against `bound`, which
/// the mode must stay below or, when it wins ties (`ties`), not exceed.
pub fn search_limit(bound: u32, ties: bool, mb_bits: u32) -> u32 {
    bound.saturating_add(u32::from(ties)).saturating_sub(mb_bits)
}
