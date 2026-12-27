//! The coded_block_flag of every block next to the current macroblock's, and of its own, as
//! 9.3.3.1.1.9 counts them: one bit each, gathered once per macroblock.

use crate::analysis::window::{CtxEntry, flag};
use crate::entropy::ctx::{CHROMA_NB, LUMA_NB, SyntaxCtx};
use crate::entropy::writer::BlockCat;

/// Bit `i` is the flag of entry `i` of `SyntaxCtx`'s counts. An unavailable neighbour's blocks
/// count 1 for an intra current macroblock and 0 for an inter one; a block that is not coded
/// counts 0 (skipped macroblocks code none).
///
/// Block counts are zero exactly where the neighbour's coded_block_pattern leaves the block
/// uncoded, so a count above zero is the flag; the flags of DC blocks are zero likewise (that of
/// an Intra16x16DCLevel block also where the neighbour is not Intra_16x16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodedFlags {
    luma: u32,
    chroma: u32,
    /// The DC flags of A and B, at their `flag` bits.
    dc: [u8; 2],
}

/// Bit `i` where byte `i` of `counts` (all at most 16) is not zero.
#[inline(always)]
fn nonzero<const N: usize>(counts: [u8; N]) -> u32 {
    (0..N).fold(0, |bits, i| bits | u32::from(counts[i] != 0) << i)
}

/// The luma flags of the four blocks of `e` beside the macroblock, whose 8x8 blocks are
/// `b8`. Beside an 8x8 macroblock transBlockN is its 8x8 block, whose coded_block_flag is
/// inferred 1 when its cbp bit is set (7.4.5.3.3): block counts do not apply.
#[inline(always)]
fn luma_edge(e: &CtxEntry, unavailable: u32, b8: [u8; 2]) -> u32 {
    if !e.available() {
        unavailable & 0xF
    } else if e.flags & flag::TRANSFORM_8X8 != 0 {
        let coded = |b: u8| u32::from(e.cbp >> b & 1) * 0b11;
        coded(b8[0]) | coded(b8[1]) << 2
    } else {
        nonzero(e.luma)
    }
}

impl CodedFlags {
    #[inline(always)]
    pub fn of(ctx: &SyntaxCtx) -> CodedFlags {
        let (a, b) = (ctx.a, ctx.b);
        let unavailable = if ctx.inter { 0 } else { u32::MAX };
        let (luma, chroma) = ctx.own_counts();
        let chroma_edge = |e: &CtxEntry| {
            if e.available() {
                nonzero(e.chroma[0]) | nonzero(e.chroma[1]) << 2
            } else {
                unavailable & 0xF
            }
        };
        let dc = |e: &CtxEntry| if e.available() { e.flags } else { unavailable as u8 };
        CodedFlags {
            luma: nonzero(luma) | luma_edge(a, unavailable, [1, 3]) << 16 | luma_edge(b, unavailable, [2, 3]) << 20,
            chroma: nonzero(chroma) | chroma_edge(a) << 8 | chroma_edge(b) << 12,
            dc: [dc(a), dc(b)],
        }
    }

    /// ctxIdxInc of coded_block_flag of block `blk` of `cat` (9.3.3.1.1.9).
    #[inline(always)]
    pub fn inc(&self, cat: BlockCat, blk: u8) -> u16 {
        let pair = |flags: u32, [a, b]: [u8; 2]| (flags >> a & 1 | (flags >> b & 1) << 1) as u16;
        let dc = |f: u8| u16::from(self.dc[0] & f != 0) | u16::from(self.dc[1] & f != 0) << 1;
        match cat {
            BlockCat::LumaDc => dc(flag::LUMA_DC),
            BlockCat::ChromaDc { comp } => dc([flag::CB_DC, flag::CR_DC][usize::from(comp)]),
            BlockCat::LumaAc | BlockCat::Luma4x4 => pair(self.luma, LUMA_NB[usize::from(blk)]),
            BlockCat::ChromaAc { comp } => pair(self.chroma, CHROMA_NB[usize::from(4 * comp + blk)]),
            BlockCat::Luma8x8 => unreachable!("an 8x8 block has no coded_block_flag in 4:2:0 (7.3.5.3.3)"),
        }
    }
}
