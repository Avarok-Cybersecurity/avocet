//! ctxIdxInc from neighbouring syntax elements (9.3.3.1.1) for the macroblocks avocet codes,
//! and from the position in a residual block (9.3.3.1.3). The derivations only P slices
//! use (skip, motion) live in `inter.rs`.

use crate::analysis::window::{COUNT_UNAVAILABLE, CtxEntry, flag};
use crate::entropy::ctx::SyntaxCtx;
use crate::entropy::nb::{NbKind, NbMb};
use crate::entropy::writer::BlockCat;
use crate::intra::modes::block_origin;

fn cond(n: Option<NbMb>, f: impl Fn(&NbMb) -> bool) -> u16 {
    u16::from(n.as_ref().is_some_and(f))
}

/// mb_type in I slices, ctxIdxOffset 3, binIdx 0 (9.3.3.1.1.3): neighbours not I_NxN.
pub fn mb_type_i(ctx: &SyntaxCtx) -> u16 {
    let f = |n: &NbMb| n.kind != NbKind::I4x4;
    cond(ctx.mb_a(), f) + cond(ctx.mb_b(), f)
}

/// transform_size_8x8_flag (9.3.3.1.1.10): neighbours with the 8x8 transform.
pub fn transform_size_8x8_flag(ctx: &SyntaxCtx) -> u16 {
    let f = |n: &NbMb| n.transform_8x8;
    cond(ctx.mb_a(), f) + cond(ctx.mb_b(), f)
}

/// intra_chroma_pred_mode, binIdx 0 (9.3.3.1.1.8): intra neighbours with a non-zero mode.
pub fn intra_chroma_pred_mode(ctx: &SyntaxCtx) -> u16 {
    let f = |n: &NbMb| n.kind.is_intra() && n.chroma_pred_mode != 0;
    cond(ctx.mb_a(), f) + cond(ctx.mb_b(), f)
}

/// coded_block_pattern prefix bin `b8` (9.3.3.1.1.4, ctxIdxOffset 73). `cbp_luma` is the
/// value being coded: its bits below `b8` are the prior bins of the current macroblock.
pub fn cbp_luma(ctx: &SyntaxCtx, cbp_luma: u8, b8: usize) -> u16 {
    let uncoded = |cbp: u8, blk: usize| (cbp >> blk) & 1 == 0;
    let a = if b8 % 2 == 1 {
        u16::from(uncoded(cbp_luma, b8 - 1))
    } else {
        cond(ctx.mb_a(), |n| uncoded(n.cbp_luma, b8 + 1))
    };
    let b = if b8 >= 2 {
        u16::from(uncoded(cbp_luma, b8 - 2))
    } else {
        cond(ctx.mb_b(), |n| uncoded(n.cbp_luma, b8 + 2))
    };
    a + 2 * b
}

/// coded_block_pattern suffix bin `bin` (0 or 1) (9.3.3.1.1.4, ctxIdxOffset 77).
pub fn cbp_chroma(ctx: &SyntaxCtx, bin: usize) -> u16 {
    let f = |n: &NbMb| if bin == 0 { n.cbp_chroma != 0 } else { n.cbp_chroma == 2 };
    cond(ctx.mb_a(), f) + 2 * cond(ctx.mb_b(), f) + if bin == 1 { 4 } else { 0 }
}

/// coded_block_flag (9.3.3.1.1.9): an unavailable neighbour counts 1 for an intra current
/// macroblock and 0 for an inter one; an available one counts its block's
/// coded_block_flag, 0 when that block is not coded (skipped macroblocks code none).
/// Block counts are zero exactly where the neighbour's coded_block_pattern leaves the block
/// uncoded, so a count above zero is the flag; the flags of DC blocks are zero likewise
/// (that of an Intra16x16DCLevel block also where the neighbour is not Intra_16x16).
#[inline(always)]
pub fn coded_block_flag(ctx: &SyntaxCtx, cat: BlockCat, blk: u8) -> u16 {
    let unavailable = u16::from(!ctx.inter);
    let count = |n: u8| match n {
        COUNT_UNAVAILABLE => unavailable,
        n => u16::from(n > 0),
    };
    let dc = |e: &CtxEntry, coded: u8| {
        if e.available() {
            u16::from(e.flags & coded != 0)
        } else {
            unavailable
        }
    };
    let (a, b) = match cat {
        BlockCat::LumaDc => (dc(ctx.a, flag::LUMA_DC), dc(ctx.b, flag::LUMA_DC)),
        BlockCat::LumaAc | BlockCat::Luma4x4 => {
            let (a, b) = ctx.luma_neighbours(usize::from(blk));
            // Beside an 8x8 macroblock transBlockN is its 8x8 block, whose coded_block_flag
            // is inferred 1 when its cbp bit is set (7.4.5.3.3): block counts do not apply.
            let (xo, yo) = block_origin(usize::from(blk));
            let eight = |e: &CtxEntry, n: u8, b8: usize| {
                if e.flags & flag::TRANSFORM_8X8 != 0 {
                    u16::from(e.cbp >> b8 & 1)
                } else {
                    count(n)
                }
            };
            (
                if xo == 0 {
                    eight(ctx.a, a, 2 * (yo / 8) + 1)
                } else {
                    count(a)
                },
                if yo == 0 { eight(ctx.b, b, 2 + xo / 8) } else { count(b) },
            )
        }
        BlockCat::ChromaDc { comp } => {
            let coded = [flag::CB_DC, flag::CR_DC][usize::from(comp)];
            (dc(ctx.a, coded), dc(ctx.b, coded))
        }
        BlockCat::ChromaAc { comp } => {
            let (a, b) = ctx.chroma_neighbours(usize::from(comp), usize::from(blk));
            (count(a), count(b))
        }
        BlockCat::Luma8x8 => unreachable!("an 8x8 block has no coded_block_flag in 4:2:0 (7.3.5.3.3)"),
    };
    a + 2 * b
}

/// ctxBlockCat (Table 9-42) of the 4:2:0 blocks.
pub fn ctx_block_cat(cat: BlockCat) -> usize {
    match cat {
        BlockCat::LumaDc => 0,
        BlockCat::LumaAc => 1,
        BlockCat::Luma4x4 => 2,
        BlockCat::ChromaDc { .. } => 3,
        BlockCat::ChromaAc { .. } => 4,
        BlockCat::Luma8x8 => 5,
    }
}

/// significant_coeff_flag and last_significant_coeff_flag at levelListIdx `idx` of a block
/// other than an 8x8 one (Equations 9-21, 9-22): levelListIdx itself. For ctxBlockCat 3 the
/// standard has Min(levelListIdx / NumC8x8, 2), NumC8x8 being 1 in 4:2:0, and codes neither
/// flag past levelListIdx 2.
#[inline(always)]
pub const fn significance(idx: usize) -> u16 {
    idx as u16
}

/// coeff_abs_level_minus1 bin `bin_idx`, after `eq1` levels equal to 1 and `gt1` levels
/// above 1 in the block (9.3.3.1.3). For ctxBlockCat 3 the standard limits `gt1` to 3
/// instead of 4: the same, as a block of four levels has at most 3 before its last.
const fn abs_level(bin_idx: usize, eq1: u8, gt1: u8) -> u8 {
    if bin_idx > 0 {
        5 + if gt1 < 4 { gt1 } else { 4 }
    } else if gt1 != 0 {
        0
    } else if eq1 < 3 {
        1 + eq1
    } else {
        4
    }
}

/// `abs_level` for the next level of a block, with where the levels coded so far have led.
#[derive(Clone, Copy, Debug)]
pub struct LevelCtx {
    /// ctxIdxInc of binIdx 0, and of every later bin.
    pub first: u8,
    pub rest: u8,
    /// The entry after a level of magnitude 1, and after a larger one.
    pub after_one: u8,
    pub after_more: u8,
}

/// Entry `e` is 0..=3 levels equal to 1 and none above, or 1..=4 above (e - 3); further
/// levels change no ctxIdxInc.
pub static LEVEL_CTX: [LevelCtx; 8] = {
    let mut out = [LevelCtx {
        first: 0,
        rest: 0,
        after_one: 0,
        after_more: 0,
    }; 8];
    let mut e = 0;
    while e < 8 {
        let (eq1, gt1) = if e < 4 { (e, 0) } else { (0, e - 3) };
        out[e as usize] = LevelCtx {
            first: abs_level(0, eq1, gt1),
            rest: abs_level(1, eq1, gt1),
            after_one: if e < 3 { e + 1 } else { e },
            after_more: if e < 4 {
                4
            } else if e < 7 {
                e + 1
            } else {
                7
            },
        };
        e += 1;
    }
    out
};
