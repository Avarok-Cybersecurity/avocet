//! residual_block_cabac() (7.3.5.3.3) for the 4:2:0 blocks, ctxBlockCat 0..=5:
//! coded_block_flag (absent for 8x8 blocks), the significance map, then the levels in
//! reverse scan order as coeff_abs_level_minus1 (UEG0, uCoff 14) and coeff_sign_flag. Both
//! passes iterate the set bits of the block's mask; no zero level is read.

use super::binarize::{BinCtx, BinSink, ueg_k};
use super::ctxinc::{self, LEVEL_CTX};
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

/// coded_block_flag of a block other than an 8x8 one (which has none in 4:2:0), its ctxIdxInc
/// `inc` (9.3.3.1.1.9).
#[inline(always)]
pub fn coded_block_flag(out: &mut impl BinSink, cat: BlockCat, inc: u16, coded: bool) {
    let [cbf, ..] = BLOCK_CAT_OFFSET[ctxinc::ctx_block_cat(cat)];
    out.bin(BinCtx::Ctx(CODED_BLOCK_FLAG + cbf + inc), coded);
}

/// Codes a block that has a non-zero level after its coded_block_flag, visiting its set `sig`
/// bits.
#[inline(always)]
pub fn coded_block(out: &mut impl BinSink, cat: BlockCat, b: Block) {
    assert_eq!(b.order.len(), cat.max_num_coeff(), "residual block length for {cat:?}");
    assert!(b.sig != 0, "only a block with a non-zero level is coded");
    let c = ctxinc::ctx_block_cat(cat);
    let [_, sig, last, abs] = BLOCK_CAT_OFFSET[c];
    if c == 5 {
        significance_map(out, &b, |i| {
            let (sig, last) = SIG_LAST_8X8[i];
            (
                SIGNIFICANT_COEFF_FLAG_8X8 + u16::from(sig),
                LAST_SIGNIFICANT_COEFF_FLAG_8X8 + u16::from(last),
            )
        });
        levels(out, &b, COEFF_ABS_LEVEL_MINUS1_8X8);
        return;
    }
    significance_map(out, &b, |i| {
        let inc = ctxinc::significance(i);
        (
            SIGNIFICANT_COEFF_FLAG + sig + inc,
            LAST_SIGNIFICANT_COEFF_FLAG + last + inc,
        )
    });
    levels(out, &b, COEFF_ABS_LEVEL_MINUS1 + abs);
}

/// significant_coeff_flag and last_significant_coeff_flag, their ctxIdx at a levelListIdx
/// from `ctxs`: the zeros up to each level, then its own flags. The block's last position
/// has neither: a level there is inferred.
#[inline(always)]
fn significance_map(out: &mut impl BinSink, b: &Block, ctxs: impl Fn(usize) -> (u16, u16)) {
    let (mut i, mut left) = (0, b.sig);
    while left != 0 {
        let k = left.trailing_zeros() as usize;
        left &= left - 1;
        for zero in i..k {
            out.bin(BinCtx::Ctx(ctxs(zero).0), false);
        }
        if k == b.order.len() - 1 {
            break;
        }
        let (sig, last) = ctxs(k);
        out.bin(BinCtx::Ctx(sig), true);
        out.bin(BinCtx::Ctx(last), left == 0);
        i = k + 1;
    }
}

/// coeff_abs_level_minus1 (ctxIdx from `base`) and coeff_sign_flag of each level, the last
/// of the coding order first.
#[inline(always)]
fn levels(out: &mut impl BinSink, b: &Block, base: u16) {
    let (mut at, mut left) = (LEVEL_CTX[0], b.sig);
    while left != 0 {
        let k = left.ilog2();
        left ^= 1 << k;
        let v = b.level(k as usize);
        let minus1 = v.unsigned_abs() - 1;
        ueg_k(out, minus1, 0, Some(v < 0), 14, |bin| {
            BinCtx::Ctx(base + u16::from(if bin == 0 { at.first } else { at.rest }))
        });
        let next = if minus1 == 0 { at.after_one } else { at.after_more };
        at = LEVEL_CTX[usize::from(next) % LEVEL_CTX.len()];
    }
}
