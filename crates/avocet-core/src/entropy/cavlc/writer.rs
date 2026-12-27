//! The CAVLC implementation of `EntropyWriter`: residual_block_cavlc (7.3.5.3.2) and the
//! ue/se/me forms of the macroblock-layer elements.

use super::{cbp, coeff_token, levels, runs, zeros};
use crate::bitstream::BitWriter;
use crate::entropy::ctx::{SyntaxCtx, combine};
use crate::entropy::mb_residual::MbResidual;
use crate::entropy::writer::{Block, BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind};
use crate::inter::Mv;
use crate::transform::scan::{ORDER8X4, deinterleave};
use alloc::vec::Vec;

#[derive(Debug)]
pub struct Cavlc {
    bits: BitWriter,
    /// P_Skip macroblocks since the last coded one (mb_skip_run, 7.3.4).
    skip_run: u32,
}

impl Cavlc {
    /// Continues `bits`, which holds the slice header.
    pub fn new(bits: BitWriter) -> Cavlc {
        Cavlc { bits, skip_run: 0 }
    }
}

/// nC for luma block `blk` (Intra16x16DCLevel uses block 0).
pub fn luma_nc(ctx: &SyntaxCtx, blk: usize) -> i32 {
    i32::from(combine(ctx.luma_neighbours(blk)))
}

/// nC for chroma AC block `blk` (raster in the 8x8 block) of component `comp`.
pub fn chroma_nc(ctx: &SyntaxCtx, comp: usize, blk: usize) -> i32 {
    i32::from(combine(ctx.chroma_neighbours(comp, blk)))
}

/// residual_block_cavlc for `b` (at most 16 levels) with context nC. The bits of `b.sig`
/// are walked from the highest frequency down; no zero level is read.
pub fn residual_block(w: &mut BitWriter, nc: i32, b: Block) {
    let max = b.order.len();
    assert!(
        max <= 16 && b.sig >> max == 0,
        "CAVLC codes at most 16 coefficients per block"
    );
    let sig = b.sig as u32;
    let total = sig.count_ones() as usize;
    if total == 0 {
        w.code_fitted(coeff_token::code_direct(nc, 0, 0));
        return;
    }
    let (mut left, mut t1, mut signs) = (sig, 0, 0u32);
    while t1 < 3 && left != 0 {
        let k = left.ilog2();
        let level = b.level(k as usize);
        if level.unsigned_abs() != 1 {
            break;
        }
        signs = signs << 1 | u32::from(level < 0);
        t1 += 1;
        left ^= 1 << k;
    }
    // coeff_token, then the trailing ones' signs, in one write (at most 16 + 3 bits).
    let ct = coeff_token::code_direct(nc, t1, total);
    w.put_fitted(u32::from(ct.len) + t1 as u32, (u32::from(ct.bits) << t1) | signs);
    if left != 0 {
        levels::write(w, &b, left, total, t1);
    }
    let zeros = sig.ilog2() as usize + 1 - total;
    if total < max {
        w.code_fitted(zeros::code_direct(zeros, total, max));
    }
    if zeros > 0 {
        runs::write(w, sig);
    }
}

impl Cavlc {
    /// P_Skip or B_Skip: one more macroblock in the next mb_skip_run.
    pub(crate) fn count_skip(&mut self) {
        self.skip_run += 1;
    }

    /// `block` has `cat.max_num_coeff()` levels; the 64 of an 8x8 block are coded as its four
    /// interleaved lists.
    fn block(&mut self, ctx: &SyntaxCtx, cat: BlockCat, blk: u8, block: Block) {
        debug_assert_eq!(
            block.order.len(),
            cat.max_num_coeff(),
            "residual block length for {cat:?}"
        );
        let nc = match cat {
            BlockCat::LumaDc => luma_nc(ctx, 0),
            BlockCat::LumaAc | BlockCat::Luma4x4 => luma_nc(ctx, usize::from(blk)),
            BlockCat::ChromaDc { .. } => -1,
            BlockCat::ChromaAc { comp } => chroma_nc(ctx, usize::from(comp), usize::from(blk)),
            BlockCat::Luma8x8 => {
                for (k, sig) in deinterleave(block.sig).into_iter().enumerate() {
                    let list = Block {
                        order: &ORDER8X4[k],
                        sig: u64::from(sig),
                        ..block
                    };
                    self.block(ctx, BlockCat::Luma4x4, 4 * blk + k as u8, list);
                }
                return;
            }
        };
        residual_block(&mut self.bits, nc, block);
    }
}

impl EntropyWriter for Cavlc {
    fn skip(&mut self, _ctx: &SyntaxCtx, skipped: bool) {
        if skipped {
            self.count_skip();
        } else {
            self.bits.ue(self.skip_run);
            self.skip_run = 0;
        }
    }

    /// Table 7-11 in I slices, Table 7-13 in P slices, Table 7-14 in B slices.
    fn mb_type(&mut self, ctx: &SyntaxCtx, t: MbType) {
        let code = match ctx.slice {
            SliceKind::I => t.i_slice_value(),
            SliceKind::P { .. } => t.p_slice_value(),
            SliceKind::B { .. } => t.b_slice_value(),
        };
        self.bits.ue(u32::from(code));
    }

    fn sub_mb_type(&mut self, _ctx: &SyntaxCtx, _part: u8, t: u8) {
        self.bits.ue(u32::from(t));
    }

    fn ref_idx(&mut self, ctx: &SyntaxCtx, list: u8, _part: u8, idx: u8) {
        self.bits.te(u32::from(ctx.slice.active_refs(list)) - 1, u32::from(idx));
    }

    fn mvd(&mut self, _ctx: &SyntaxCtx, _list: u8, _part: u8, mvd: Mv) {
        self.bits.se(i32::from(mvd.x));
        self.bits.se(i32::from(mvd.y));
    }

    fn transform_8x8_flag(&mut self, _ctx: &SyntaxCtx, on: bool) {
        self.bits.flag(on);
    }

    fn intra_pred(&mut self, _ctx: &SyntaxCtx, modes: &IntraPredSyntax) {
        let luma8x8 = modes.luma8x8.iter().flatten();
        for m in modes.luma4x4.iter().flatten().chain(luma8x8) {
            match m {
                None => self.bits.flag(true),
                Some(rem) => {
                    self.bits.flag(false);
                    self.bits.put(3, u32::from(*rem));
                }
            }
        }
        self.bits.ue(u32::from(modes.chroma));
    }

    fn cbp(&mut self, ctx: &SyntaxCtx, luma: u8, chroma: u8) {
        self.bits.ue(if ctx.inter {
            cbp::inter_code_num(luma, chroma)
        } else {
            cbp::intra_code_num(luma, chroma)
        });
    }

    fn qp_delta(&mut self, _ctx: &SyntaxCtx, delta: i8) {
        self.bits.se(i32::from(delta));
    }

    fn residual(&mut self, ctx: &SyntaxCtx, blocks: &MbResidual) {
        blocks.for_each(|cat, blk, block| self.block(ctx, cat, blk, block));
    }

    fn end_mb(&mut self, _last_in_slice: bool) {}

    fn finish(mut self) -> Vec<u8> {
        if self.skip_run > 0 {
            self.bits.ue(self.skip_run);
        }
        self.bits.trailing_bits();
        self.bits.into_bytes()
    }
}
