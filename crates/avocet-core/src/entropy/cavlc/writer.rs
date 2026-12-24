//! The CAVLC implementation of `EntropyWriter`: residual_block_cavlc (7.3.5.3.2) and the
//! ue/se/me forms of the macroblock-layer elements.

use super::{cbp, coeff_token, levels, runs, zeros};
use crate::bitstream::BitWriter;
use crate::entropy::writer::{BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind, SyntaxCtx};
use crate::inter::Mv;
use crate::transform::scan::interleave8x8;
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

/// nC from the available neighbours' counts (9.2.1 step 7).
fn combine(a: Option<u8>, b: Option<u8>) -> i32 {
    match (a, b) {
        (Some(a), Some(b)) => (i32::from(a) + i32::from(b) + 1) >> 1,
        (Some(n), None) | (None, Some(n)) => i32::from(n),
        (None, None) => 0,
    }
}

/// nC for luma block `blk` (Intra16x16DCLevel uses block 0).
pub fn luma_nc(ctx: &SyntaxCtx, blk: usize) -> i32 {
    let (a, b) = ctx.luma_neighbours(blk);
    combine(a, b)
}

/// nC for chroma AC block `blk` (raster in the 8x8 block) of component `comp`.
pub fn chroma_nc(ctx: &SyntaxCtx, comp: usize, blk: usize) -> i32 {
    let (a, b) = ctx.chroma_neighbours(comp, blk);
    combine(a, b)
}

/// residual_block_cavlc for `coeffs` (coding order, length maxNumCoeff) with context nC.
/// The non-zero positions are one bit mask, walked from the highest frequency down.
pub fn residual_block(w: &mut BitWriter, nc: i32, coeffs: &[i32]) {
    let max = coeffs.len();
    assert!(max <= 16, "CAVLC codes at most 16 coefficients per block");
    let mask = coeffs
        .iter()
        .enumerate()
        .fold(0u32, |m, (k, &c)| m | (u32::from(c != 0) << k));
    let total = mask.count_ones() as usize;
    if total == 0 {
        w.code_fitted(coeff_token::code_direct(nc, 0, 0));
        return;
    }
    // Levels highest frequency first, with their positions.
    let (mut levels, mut pos) = ([0i32; 16], [0u8; 16]);
    let mut m = mask;
    for i in 0..total {
        let k = 31 - m.leading_zeros();
        levels[i] = coeffs[k as usize];
        pos[i] = k as u8;
        m ^= 1 << k;
    }
    let levels = &levels[..total];
    let mut t1 = 0;
    while t1 < total.min(3) && levels[t1].unsigned_abs() == 1 {
        t1 += 1;
    }
    // coeff_token, then the trailing ones' signs, in one write (at most 16 + 3 bits).
    let ct = coeff_token::code_direct(nc, t1, total);
    let signs = levels[..t1].iter().fold(0u32, |s, &l| (s << 1) | u32::from(l < 0));
    w.put_fitted(u32::from(ct.len) + t1 as u32, (u32::from(ct.bits) << t1) | signs);
    levels::write(w, levels, t1);
    let mut zeros_left = usize::from(pos[0]) + 1 - total;
    if total < max {
        w.code_fitted(zeros::code_direct(zeros_left, total, max));
    }
    let mut i = 0;
    while zeros_left > 0 && i + 1 < total {
        let run = usize::from(pos[i] - pos[i + 1] - 1);
        w.code_fitted(runs::code_direct(run, zeros_left));
        zeros_left -= run;
        i += 1;
    }
}

impl EntropyWriter for Cavlc {
    fn skip(&mut self, _ctx: &SyntaxCtx, skipped: bool) {
        if skipped {
            self.skip_run += 1;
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

    fn residual(&mut self, ctx: &SyntaxCtx, cat: BlockCat, blk: u8, coeffs: &[i32]) {
        assert_eq!(coeffs.len(), cat.max_num_coeff(), "residual block length for {cat:?}");
        if cat == BlockCat::Luma8x8 {
            let levels: &[i32; 64] = coeffs.try_into().expect("64 levels");
            for (k, list) in interleave8x8(levels).iter().enumerate() {
                self.residual(ctx, BlockCat::Luma4x4, 4 * blk + k as u8, list);
            }
            return;
        }
        let nc = match cat {
            BlockCat::LumaDc => luma_nc(ctx, 0),
            BlockCat::LumaAc | BlockCat::Luma4x4 => luma_nc(ctx, usize::from(blk)),
            BlockCat::ChromaDc { .. } => -1,
            BlockCat::ChromaAc { comp } => chroma_nc(ctx, usize::from(comp), usize::from(blk)),
            BlockCat::Luma8x8 => unreachable!("split into its 4x4 lists above"),
        };
        residual_block(&mut self.bits, nc, coeffs);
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
