//! residual_block_cabac() (7.3.5.3.3) for the 4:2:0 blocks, ctxBlockCat 0..=5:
//! coded_block_flag (absent for 8x8 blocks), the significance map, then the levels in
//! reverse scan order as coeff_abs_level_minus1 (UEG0, uCoff 14) and coeff_sign_flag.

use super::binarize::{BinCtx, BinSink, ueg_k};
use super::ctxinc;
use super::tables::{BLOCK_CAT_OFFSET, SIG_LAST_8X8};
use crate::entropy::writer::BlockCat;

pub const CODED_BLOCK_FLAG: u16 = 85;
pub const SIGNIFICANT_COEFF_FLAG: u16 = 105;
pub const LAST_SIGNIFICANT_COEFF_FLAG: u16 = 166;
pub const COEFF_ABS_LEVEL_MINUS1: u16 = 227;
/// ctxIdxOffsets of the frame-coded ctxBlockCat 5 elements (Table 9-34).
pub const SIGNIFICANT_COEFF_FLAG_8X8: u16 = 402;
pub const LAST_SIGNIFICANT_COEFF_FLAG_8X8: u16 = 417;
pub const COEFF_ABS_LEVEL_MINUS1_8X8: u16 = 426;

/// ctxIdx of significant_coeff_flag and last_significant_coeff_flag at levelListIdx `i`.
fn sig_last(c: usize, sig: u16, last: u16, i: usize) -> (u16, u16) {
    if c == 5 {
        let (s, l) = SIG_LAST_8X8[i];
        (
            SIGNIFICANT_COEFF_FLAG_8X8 + u16::from(s),
            LAST_SIGNIFICANT_COEFF_FLAG_8X8 + u16::from(l),
        )
    } else {
        let inc = ctxinc::significance(c, i);
        (
            SIGNIFICANT_COEFF_FLAG + sig + inc,
            LAST_SIGNIFICANT_COEFF_FLAG + last + inc,
        )
    }
}

/// Codes one block. `coeffs` holds maxNumCoeff levels in coding order; `cbf_inc` is the
/// ctxIdxInc of its coded_block_flag (9.3.3.1.1.9), unused for an 8x8 block, which is coded
/// only when its cbp bit is set and so must hold a non-zero level.
pub fn residual_block(out: &mut impl BinSink, cat: BlockCat, cbf_inc: u16, coeffs: &[i32]) {
    assert_eq!(coeffs.len(), cat.max_num_coeff(), "residual block length for {cat:?}");
    let c = ctxinc::ctx_block_cat(cat);
    let [cbf, sig, last, abs] = BLOCK_CAT_OFFSET[c];
    let end = coeffs.iter().rposition(|&v| v != 0);
    if c == 5 {
        assert!(end.is_some(), "an 8x8 block is coded only with a non-zero level");
    } else {
        out.bin(BinCtx::Ctx(CODED_BLOCK_FLAG + cbf + cbf_inc), end.is_some());
    }
    let Some(end) = end else { return };
    for (i, &v) in coeffs[..coeffs.len() - 1].iter().enumerate().take(end + 1) {
        let (sig_ctx, last_ctx) = sig_last(c, sig, last, i);
        out.bin(BinCtx::Ctx(sig_ctx), v != 0);
        if v != 0 {
            out.bin(BinCtx::Ctx(last_ctx), i == end);
        }
    }
    let abs_base = if c == 5 {
        COEFF_ABS_LEVEL_MINUS1_8X8
    } else {
        COEFF_ABS_LEVEL_MINUS1 + abs
    };
    let (mut eq1, mut gt1) = (0u16, 0u16);
    for &v in coeffs[..=end].iter().rev().filter(|&&v| v != 0) {
        let minus1 = v.unsigned_abs() - 1;
        let level = i32::try_from(minus1).expect("coefficient level fits i32");
        ueg_k(out, level, 0, false, 14, |bin| {
            BinCtx::Ctx(abs_base + ctxinc::abs_level(c, bin, eq1, gt1))
        });
        out.bin(BinCtx::Bypass, v < 0);
        if minus1 == 0 {
            eq1 += 1;
        } else {
            gt1 += 1;
        }
    }
}
