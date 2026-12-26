//! ctxIdxInc from neighbouring syntax elements (9.3.3.1.1) for the macroblocks avocet codes,
//! and from the position in a residual block (9.3.3.1.3). The derivations only P slices
//! use (skip, motion) live in `inter.rs`.

use crate::analysis::window::COUNT_UNAVAILABLE;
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
/// uncoded, so a count above zero is the flag.
pub fn coded_block_flag(ctx: &SyntaxCtx, cat: BlockCat, blk: u8) -> u16 {
    let unavailable = u16::from(!ctx.inter);
    let count = |n: u8| match n {
        COUNT_UNAVAILABLE => unavailable,
        n => u16::from(n > 0),
    };
    let (a, b) = match cat {
        BlockCat::LumaDc => {
            let f = |n: Option<NbMb>| n.map_or(unavailable, |n| u16::from(n.kind == NbKind::I16x16 && n.luma_dc_coded));
            (f(ctx.mb_a()), f(ctx.mb_b()))
        }
        BlockCat::LumaAc | BlockCat::Luma4x4 => {
            let (a, b) = ctx.luma_neighbours(usize::from(blk));
            // Beside an 8x8 macroblock transBlockN is its 8x8 block, whose coded_block_flag
            // is inferred 1 when its cbp bit is set (7.4.5.3.3): block counts do not apply.
            let (xo, yo) = block_origin(usize::from(blk));
            let eight = |n: Option<NbMb>, b8: usize| {
                n.filter(|n| n.transform_8x8)
                    .map(|n| u16::from((n.cbp_luma >> b8) & 1 != 0))
            };
            let a8 = if xo == 0 {
                eight(ctx.mb_a(), 2 * (yo / 8) + 1)
            } else {
                None
            };
            let b8 = if yo == 0 { eight(ctx.mb_b(), 2 + xo / 8) } else { None };
            (a8.unwrap_or(count(a)), b8.unwrap_or(count(b)))
        }
        BlockCat::ChromaDc { comp } => {
            let f = |n: Option<NbMb>| n.map_or(unavailable, |n| u16::from(n.chroma_dc_coded[usize::from(comp)]));
            (f(ctx.mb_a()), f(ctx.mb_b()))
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

/// significant_coeff_flag and last_significant_coeff_flag at levelListIdx `idx`
/// (Equations 9-21, 9-22 with NumC8x8 = 1 for 4:2:0).
pub fn significance(cat: usize, idx: usize) -> u16 {
    if cat == 3 { idx.min(2) as u16 } else { idx as u16 }
}

/// coeff_abs_level_minus1 bin `bin_idx`, after `eq1` levels equal to 1 and `gt1` levels
/// above 1 in the block (9.3.3.1.3).
pub fn abs_level(cat: usize, bin_idx: usize, eq1: u16, gt1: u16) -> u16 {
    if bin_idx == 0 {
        if gt1 != 0 { 0 } else { (1 + eq1).min(4) }
    } else {
        5 + gt1.min(4 - u16::from(cat == 3))
    }
}
