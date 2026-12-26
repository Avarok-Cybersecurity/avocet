//! residual_block_cabac() (7.3.5.3.3) for the 4:2:0 blocks, ctxBlockCat 0..=5:
//! coded_block_flag (absent for 8x8 blocks), the significance map, then the levels in
//! reverse scan order as coeff_abs_level_minus1 (UEG0, uCoff 14) and coeff_sign_flag.

use super::binarize::{BinCtx, BinSink, ueg_k};
use super::ctxinc;
use super::tables::{BLOCK_CAT_OFFSET, SIG_LAST_8X8};
use crate::entropy::writer::{Block, BlockCat};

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

/// Codes one block, visiting its set `sig` bits; `cbf_inc` is the ctxIdxInc of its
/// coded_block_flag (9.3.3.1.1.9), unused for an 8x8 block, which is coded only when its cbp
/// bit is set and so must hold a non-zero level.
pub fn residual_block(out: &mut impl BinSink, cat: BlockCat, cbf_inc: u16, b: Block) {
    let max = b.order.len();
    assert_eq!(max, cat.max_num_coeff(), "residual block length for {cat:?}");
    let c = ctxinc::ctx_block_cat(cat);
    let [cbf, sig, last, abs] = BLOCK_CAT_OFFSET[c];
    if c == 5 {
        assert!(b.sig != 0, "an 8x8 block is coded only with a non-zero level");
    } else {
        out.bin(BinCtx::Ctx(CODED_BLOCK_FLAG + cbf + cbf_inc), b.sig != 0);
    }
    let Some(end) = b.sig.checked_ilog2() else { return };
    let end = end as usize;
    for i in 0..=end.min(max - 2) {
        let (sig_ctx, last_ctx) = sig_last(c, sig, last, i);
        let coded = b.sig >> i & 1 != 0;
        out.bin(BinCtx::Ctx(sig_ctx), coded);
        if coded {
            out.bin(BinCtx::Ctx(last_ctx), i == end);
        }
    }
    let abs_base = if c == 5 {
        COEFF_ABS_LEVEL_MINUS1_8X8
    } else {
        COEFF_ABS_LEVEL_MINUS1 + abs
    };
    let (mut eq1, mut gt1, mut left) = (0u16, 0u16, b.sig);
    while left != 0 {
        let k = left.ilog2();
        left ^= 1 << k;
        let v = b.level(k as usize);
        let minus1 = v.abs() - 1;
        ueg_k(out, minus1, 0, false, 14, |bin| {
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
