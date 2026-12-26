//! P- and B-slice syntax elements: mb_skip_flag, mb_type of P and B slices and sub_mb_type
//! of P slices (Tables 9-37, 9-38, 9-39, 9-41), ref_idx_lX and mvd_lX with their ctxIdxInc
//! (9.3.3.1.1.1, 9.3.3.1.1.3, 9.3.3.1.1.6, 9.3.3.1.1.7). Pure functions; `Cabac` calls them
//! with neighbours from `SyntaxCtx`.

use super::binarize::{BinCtx, BinSink, table_bins, ueg_k, unary};
use super::elements::{IMbTypeCtx, mb_type_i_bins};
use super::tables::{MB_TYPE_B, MB_TYPE_P, SUB_MB_TYPE_P};

pub const MB_SKIP_P: u16 = 11;
pub const MB_SKIP_B: u16 = 24;
pub const MB_TYPE_B_PREFIX: u16 = 27;
pub const MB_TYPE_P_PREFIX: u16 = 14;
pub const SUB_MB_TYPE_P_OFFSET: u16 = 21;
pub const MVD_X: u16 = 40;
pub const MVD_Y: u16 = 47;
pub const REF_IDX: u16 = 54;

pub use crate::entropy::nb::PartNb;

/// mb_skip_flag (ctxIdxOffset `offset`: 11 in P slices, 24 in B slices): neighbours that
/// are available and not skipped.
pub fn mb_skip_flag(out: &mut impl BinSink, offset: u16, skip: bool, a: PartNb, b: PartNb) {
    let f = |n: PartNb| u16::from(!matches!(n, PartNb::Unavailable | PartNb::Skip));
    out.bin(BinCtx::Ctx(offset + f(a) + f(b)), skip);
}

/// An inter mb_type 0..=22 of a B slice (Table 9-37): binIdx 0 by the neighbours that are
/// available and neither B_Skip nor B_Direct_16x16 (`inc0`), binIdx 1 at 3, binIdx 2 at 5
/// after b1 = 0 and 4 after b1 = 1 (Table 9-41), the rest at 5.
pub fn mb_type_b_inter(out: &mut impl BinSink, mb_type: u8, inc0: u16) {
    assert!(mb_type < 23, "B mb_type {mb_type} is not an inter type");
    b_prefix(out, MB_TYPE_B[usize::from(mb_type)], inc0);
}

/// An intra mb_type of a B slice: the prefix of Table 9-37, then the I-slice bin string of
/// mb_type - 23 coded with the suffix contexts (ctxIdxOffset 32).
pub fn mb_type_b_intra(out: &mut impl BinSink, i_mb_type: u8, inc0: u16) {
    b_prefix(out, MB_TYPE_B[23], inc0);
    mb_type_i_bins(out, i_mb_type, IMbTypeCtx::BSuffix);
}

fn b_prefix(out: &mut impl BinSink, code: crate::bitstream::Code, inc0: u16) {
    table_bins(out, code, |bin, prior| {
        let inc = match bin {
            0 => inc0,
            1 => 3,
            2 if (prior >> 1) & 1 != 0 => 4,
            _ => 5,
        };
        BinCtx::Ctx(MB_TYPE_B_PREFIX + inc)
    });
}

/// mb_type 0..=3 of a P slice (prefix only; Table 9-39 row 14, Table 9-41).
pub fn mb_type_p_inter(out: &mut impl BinSink, mb_type: u8) {
    assert!(mb_type < 4, "P mb_type {mb_type} is not an inter type avocet codes");
    let code = MB_TYPE_P[usize::from(mb_type)].expect("Table 9-37 bin string");
    table_bins(out, code, |bin, prior| {
        let inc = match bin {
            0 => 0,
            1 => 1,
            _ => {
                if (prior >> 1) & 1 != 1 {
                    2
                } else {
                    3
                }
            }
        };
        BinCtx::Ctx(MB_TYPE_P_PREFIX + inc)
    });
}

/// An intra mb_type of a P slice: the prefix of Table 9-37, then the I-slice bin string of
/// mb_type - 5 coded with the suffix contexts (ctxIdxOffset 17).
pub fn mb_type_p_intra(out: &mut impl BinSink, i_mb_type: u8) {
    let prefix = MB_TYPE_P[5].expect("Table 9-37 intra prefix");
    table_bins(out, prefix, |_, _| BinCtx::Ctx(MB_TYPE_P_PREFIX));
    mb_type_i_bins(out, i_mb_type, IMbTypeCtx::PSuffix);
}

/// sub_mb_type of a P slice (ctxIdxOffset 21, ctxIdxInc = binIdx).
pub fn sub_mb_type_p(out: &mut impl BinSink, sub_type: u8) {
    let code = SUB_MB_TYPE_P[usize::from(sub_type)];
    table_bins(out, code, |bin, _| BinCtx::Ctx(SUB_MB_TYPE_P_OFFSET + bin as u16));
}

/// ref_idx_l0 (U binarisation; Table 9-39 row 54, 9.3.3.1.1.6).
pub fn ref_idx(out: &mut impl BinSink, value: u8, a: PartNb, b: PartNb) {
    let f = |n: PartNb| u16::from(matches!(n, PartNb::Inter { ref_idx, .. } if ref_idx > 0));
    let inc0 = f(a) + 2 * f(b);
    unary(out, u32::from(value), |bin| {
        BinCtx::Ctx(
            REF_IDX
                + match bin {
                    0 => inc0,
                    1 => 4,
                    _ => 5,
                },
        )
    });
}

/// ctxIdxInc of mvd_l0 component `comp` at binIdx 0 (9.3.3.1.1.7) from absMvdComp of A, B.
pub fn mvd_inc(a: PartNb, b: PartNb, comp: usize) -> u16 {
    let abs = |n: PartNb| match n {
        PartNb::Inter { mvd, .. } => u16::from(mvd[comp]),
        _ => 0,
    };
    let sum = abs(a) + abs(b);
    if sum > 32 {
        2
    } else if sum > 2 {
        1
    } else {
        0
    }
}

/// mvd_l0 component `comp` (UEG3, signedValFlag 1, uCoff 9; Table 9-39 rows 40 and 47).
#[inline(always)]
pub fn mvd(out: &mut impl BinSink, value: i32, comp: usize, a: PartNb, b: PartNb) {
    let offset = if comp == 0 { MVD_X } else { MVD_Y };
    let inc0 = mvd_inc(a, b, comp);
    let sign = (value != 0).then_some(value < 0);
    ueg_k(out, value.unsigned_abs(), 3, sign, 9, |bin| {
        BinCtx::Ctx(
            offset
                + match bin {
                    0 => inc0,
                    1..=3 => 2 + bin as u16,
                    _ => 6,
                },
        )
    });
}
