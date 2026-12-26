//! The macroblock-layer syntax elements of I macroblocks: binarisation (Table 9-34) and
//! ctxIdx (Tables 9-39 and 9-41) of mb_type, the intra prediction modes,
//! coded_block_pattern, mb_qp_delta and end_of_slice_flag.

use super::binarize::{BinCtx, BinSink, fixed_length, table_bins, truncated_unary, unary};
use super::ctxinc;
use super::tables::MB_TYPE_I;
use crate::entropy::ctx::SyntaxCtx;
use crate::entropy::writer::{IntraPredSyntax, MbType};

pub const MB_TYPE_I_SLICE: u16 = 3;
pub const MB_TYPE_P_SUFFIX: u16 = 17;
pub const MB_TYPE_B_SUFFIX: u16 = 32;
pub const MB_QP_DELTA: u16 = 60;
pub const INTRA_CHROMA_PRED_MODE: u16 = 64;
pub const PREV_INTRA_PRED_MODE_FLAG: u16 = 68;
pub const REM_INTRA_PRED_MODE: u16 = 69;
pub const CBP_LUMA: u16 = 73;
pub const CBP_CHROMA: u16 = 77;
pub const TRANSFORM_SIZE_8X8_FLAG: u16 = 399;

/// Where an I mb_type bin string is coded: alone in an I slice (ctxIdxOffset 3, binIdx 0
/// from the neighbours) or as the suffix of a P-slice mb_type (ctxIdxOffset 17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IMbTypeCtx {
    ISlice {
        inc0: u16,
    },
    PSuffix,
    /// The suffix of an intra mb_type in a B slice: P's pattern at ctxIdxOffset 32.
    BSuffix,
}

/// The bin string of I mb_type `mb_type` (0..=24; I_PCM is not coded) of Table 9-36.
pub fn mb_type_i_bins(out: &mut impl BinSink, mb_type: u8, at: IMbTypeCtx) {
    assert!(mb_type < 25, "mb_type {mb_type}: I_PCM is not coded");
    table_bins(out, MB_TYPE_I[usize::from(mb_type)], |bin, prior| {
        let b3 = (prior >> 3) & 1 != 0;
        if bin == 1 {
            return BinCtx::Terminate;
        }
        BinCtx::Ctx(match at {
            IMbTypeCtx::ISlice { inc0 } => {
                MB_TYPE_I_SLICE
                    + match bin {
                        0 => inc0,
                        2 => 3,
                        3 => 4,
                        4 | 5 if b3 => bin as u16 + 1,
                        4 | 5 => bin as u16 + 2,
                        _ => 7,
                    }
            }
            IMbTypeCtx::PSuffix | IMbTypeCtx::BSuffix => {
                let offset = if matches!(at, IMbTypeCtx::PSuffix) {
                    MB_TYPE_P_SUFFIX
                } else {
                    MB_TYPE_B_SUFFIX
                };
                offset
                    + match bin {
                        0 => 0,
                        2 => 1,
                        3 => 2,
                        4 if b3 => 2,
                        _ => 3,
                    }
            }
        })
    });
}

/// mb_type of an I macroblock in an I slice.
pub fn mb_type_i(out: &mut impl BinSink, ctx: &SyntaxCtx, t: MbType) {
    let inc0 = ctxinc::mb_type_i(ctx);
    mb_type_i_bins(out, t.i_slice_value(), IMbTypeCtx::ISlice { inc0 });
}

/// transform_size_8x8_flag (FL, cMax 1).
pub fn transform_size_8x8_flag(out: &mut impl BinSink, ctx: &SyntaxCtx, on: bool) {
    out.bin(
        BinCtx::Ctx(TRANSFORM_SIZE_8X8_FLAG + ctxinc::transform_size_8x8_flag(ctx)),
        on,
    );
}

/// prev_intra4x4_pred_mode_flag / rem_intra4x4_pred_mode per block (the 8x8 forms use the
/// same contexts, Table 9-34), then intra_chroma_pred_mode (TU, cMax 3).
pub fn intra_pred(out: &mut impl BinSink, ctx: &SyntaxCtx, modes: &IntraPredSyntax) {
    for m in modes.luma4x4.iter().flatten().chain(modes.luma8x8.iter().flatten()) {
        out.bin(BinCtx::Ctx(PREV_INTRA_PRED_MODE_FLAG), m.is_none());
        if let Some(rem) = m {
            fixed_length(out, u32::from(*rem), 7, |_| BinCtx::Ctx(REM_INTRA_PRED_MODE));
        }
    }
    let inc0 = ctxinc::intra_chroma_pred_mode(ctx);
    truncated_unary(out, u32::from(modes.chroma), 3, |bin| {
        BinCtx::Ctx(INTRA_CHROMA_PRED_MODE + if bin == 0 { inc0 } else { 3 })
    });
}

/// coded_block_pattern (9.3.2.6): FL prefix of CodedBlockPatternLuma, TU suffix (cMax 2)
/// of CodedBlockPatternChroma.
pub fn cbp(out: &mut impl BinSink, ctx: &SyntaxCtx, luma: u8, chroma: u8) {
    fixed_length(out, u32::from(luma), 15, |b8| {
        BinCtx::Ctx(CBP_LUMA + ctxinc::cbp_luma(ctx, luma, b8))
    });
    truncated_unary(out, u32::from(chroma), 2, |bin| {
        BinCtx::Ctx(CBP_CHROMA + ctxinc::cbp_chroma(ctx, bin))
    });
}

/// mb_qp_delta (9.3.2.7): U of its Table 9-3 mapping. `prev_nonzero` is ctxIdxInc of
/// binIdx 0 (9.3.3.1.1.5): the previous macroblock of the slice coded a non-zero delta.
pub fn mb_qp_delta(out: &mut impl BinSink, delta: i8, prev_nonzero: bool) {
    let d = i32::from(delta);
    let mapped = if d > 0 { 2 * d - 1 } else { -2 * d } as u32;
    unary(out, mapped, |bin| {
        BinCtx::Ctx(
            MB_QP_DELTA
                + match bin {
                    0 => u16::from(prev_nonzero),
                    1 => 2,
                    _ => 3,
                },
        )
    });
}

pub fn end_of_slice_flag(out: &mut impl BinSink, last: bool) {
    out.bin(BinCtx::Terminate, last);
}
