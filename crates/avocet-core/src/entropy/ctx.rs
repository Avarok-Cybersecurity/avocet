//! The neighbour values both entropy coders derive their contexts from (CAVLC nC, 9.2.1;
//! CABAC ctxIdxInc, 9.3.3.1.1), read from the context entries of macroblocks A and B and the
//! current macroblock's own state when a syntax element asks for them.

use super::nb::{NbMb, PartNb};
use super::summary::MbSummary;
use super::writer::SliceKind;
use crate::analysis::decision::{LumaMode, MbHead};
use crate::analysis::window::{COUNT_UNAVAILABLE, CtxEntry, Window};
use crate::intra::modes::{ModeNb, block_at, block_origin};

/// The syntax context of one macroblock.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxCtx<'a> {
    pub slice: SliceKind,
    /// Whether the current macroblock is inter predicted (selects the me(v) column of
    /// coded_block_pattern, Table 9-4).
    pub inter: bool,
    /// Macroblocks A (its right column) and B (its bottom row), residual fields filled.
    pub a: &'a CtxEntry,
    pub b: &'a CtxEntry,
    cur: &'a LumaMode,
    /// TotalCoeff of the current macroblock's luma blocks (luma4x4BlkIdx), of the blocks
    /// left of its block column 0 (by row) and of those above its row 0 (by column).
    luma: [u8; 24],
    /// The same of its chroma AC blocks (Cb's four, Cr's four), the blocks left of them
    /// (Cb's two, Cr's two) and above them.
    chroma: [u8; 16],
}

/// Where `SyntaxCtx::luma` has the blocks A and B of each luma block (6.4.11.4).
static LUMA_NB: [[u8; 2]; 16] = {
    let mut out = [[0; 2]; 16];
    let mut blk = 0;
    while blk < 16 {
        let (xo, yo) = block_origin(blk);
        let (bx, by) = (xo / 4, yo / 4);
        out[blk] = [
            if bx > 0 { block_at(bx - 1, by) } else { 16 + by } as u8,
            if by > 0 { block_at(bx, by - 1) } else { 20 + bx } as u8,
        ];
        blk += 1;
    }
    out
};

/// Where `SyntaxCtx::chroma` has the blocks A and B of each chroma block (6.4.11.5).
static CHROMA_NB: [[u8; 2]; 8] = {
    let mut out = [[0; 2]; 8];
    let mut i = 0;
    while i < 8 {
        let (c, bx, by) = (i / 4, i % 2, i % 4 / 2);
        out[i] = [
            if bx > 0 { i - 1 } else { 8 + 2 * c + by } as u8,
            if by > 0 { i - 2 } else { 12 + 2 * c + bx } as u8,
        ];
        i += 1;
    }
    out
};

impl<'a> SyntaxCtx<'a> {
    /// The context of `cur` (summary `sum`) in a slice of kind `slice`, its neighbours read
    /// from `win`, whose entries carry the residual fields.
    pub fn from_window(slice: SliceKind, win: &Window<'a>, cur: &'a MbHead, sum: &MbSummary) -> SyntaxCtx<'a> {
        let (a, b) = (win.a, win.b);
        let (mut luma, mut chroma) = ([0; 24], [0; 16]);
        luma[..16].copy_from_slice(&sum.luma);
        luma[16..20].copy_from_slice(&a.luma);
        luma[20..].copy_from_slice(&b.luma);
        chroma[..8].copy_from_slice(sum.chroma.as_flattened());
        chroma[8..12].copy_from_slice(a.chroma.as_flattened());
        chroma[12..].copy_from_slice(b.chroma.as_flattened());
        SyntaxCtx {
            slice,
            inter: !cur.is_intra(),
            a,
            b,
            cur: &cur.luma_mode,
            luma,
            chroma,
        }
    }

    /// Tells the contexts of the blocks that follow how many levels luma block `blk` has.
    pub fn luma_coded(&mut self, blk: usize, count: u8) {
        self.luma[blk] = count;
    }

    /// The same of block `blk` of chroma component `comp`.
    pub fn chroma_coded(&mut self, comp: usize, blk: usize, count: u8) {
        self.chroma[4 * comp + blk] = count;
    }

    /// Macroblocks A and B as wholes, when available.
    pub fn mb_a(&self) -> Option<NbMb> {
        NbMb::of_entry(self.a)
    }

    pub fn mb_b(&self) -> Option<NbMb> {
        NbMb::of_entry(self.b)
    }

    /// Modes of the blocks left of the macroblock (by row) and above it (by column).
    pub fn left_modes(&self) -> [ModeNb; 4] {
        self.a.modes.map(ModeNb)
    }

    pub fn top_modes(&self) -> [ModeNb; 4] {
        self.b.modes.map(ModeNb)
    }

    /// The partitions A and B of the partition whose top-left 4x4 block is (bx, by) as list
    /// `list` (0 or 1) sees them (6.4.11.7): inside the current macroblock, where they are
    /// partitions coded earlier, or in macroblock A or B.
    pub fn part_neighbours(&self, list: u8, bx: usize, by: usize) -> (PartNb, PartNb) {
        let list = usize::from(list);
        let a = if bx > 0 {
            PartNb::in_mb(self.cur, list, bx - 1, by)
        } else {
            PartNb::of_entry(self.a, list, by / 2)
        };
        let b = if by > 0 {
            PartNb::in_mb(self.cur, list, bx, by - 1)
        } else {
            PartNb::of_entry(self.b, list, bx / 2)
        };
        (a, b)
    }

    /// TotalCoeff of the luma blocks A and B of block `blk` (6.4.11.4), with the
    /// `COUNT_UNAVAILABLE` bit set where their macroblock is not available.
    #[inline(always)]
    pub fn luma_neighbours(&self, blk: usize) -> (u8, u8) {
        let [a, b] = LUMA_NB[blk];
        (self.luma[usize::from(a) % 24], self.luma[usize::from(b) % 24])
    }

    /// The same for chroma block `blk` (raster in the 8x8 block) of component `comp`
    /// (6.4.11.5).
    #[inline(always)]
    pub fn chroma_neighbours(&self, comp: usize, blk: usize) -> (u8, u8) {
        let [a, b] = CHROMA_NB[4 * comp + blk];
        (self.chroma[usize::from(a) % 16], self.chroma[usize::from(b) % 16])
    }
}

/// nC from the neighbours' counts (9.2.1 step 7): their rounded mean, the only available
/// one, or 0. The sum tells the three apart, counts being at most 16.
#[inline(always)]
pub fn combine((a, b): (u8, u8)) -> u8 {
    const _: () = assert!(COUNT_UNAVAILABLE == 0x80);
    let sum = u32::from(a) + u32::from(b);
    (if sum < 0x80 { (sum + 1) >> 1 } else { sum & 0x7F }) as u8
}
