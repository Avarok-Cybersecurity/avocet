//! The CABAC implementation of `EntropyWriter`: slice_data() with entropy_coding_mode_flag
//! 1 (7.3.4) for the macroblocks `mb_layer` hands it.

use super::coded::CodedFlags;
use super::coder::{Bins, Coder};
use super::contexts::InitSet;
use super::{elements, inter, residual};
use crate::analysis::window::{CtxEntry, flag};
use crate::bitstream::BitWriter;
use crate::entropy::ctx::SyntaxCtx;
use crate::entropy::mb_residual::MbResidual;
use crate::entropy::nb::{NbKind, NbMb, PartNb};
use crate::entropy::writer::{BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind};
use crate::inter::{Mv, Partition};
use alloc::vec::Vec;

#[derive(Debug)]
pub struct Cabac {
    coder: Coder,
    set: InitSet,
    /// mb_qp_delta of the previous macroblock of the slice was non-zero (9.3.3.1.1.5).
    prev_qp_delta_nonzero: bool,
    qp_delta_nonzero: bool,
    /// The partitioning of the current inter macroblock, set by its mb_type.
    partition: Option<Partition>,
}

impl Cabac {
    /// Continues `bits`, which holds the slice header: cabac_alignment_one_bits up to the
    /// byte boundary, then the engine and contexts initialised for SliceQPY `slice_qp`.
    pub fn new(mut bits: BitWriter, set: InitSet, slice_qp: u8) -> Cabac {
        while !bits.is_byte_aligned() {
            bits.flag(true);
        }
        Cabac {
            coder: Coder::new(bits, set, slice_qp),
            set,
            prev_qp_delta_nonzero: false,
            qp_delta_nonzero: false,
            partition: None,
        }
    }

    /// Bins coded so far in this slice (for the cabac_zero_word count of 9.3.4.6).
    pub fn bins(&self) -> u64 {
        self.coder.bins()
    }

    /// A whole P_Skip or B_Skip macroblock of a slice of kind `slice` beside macroblocks A and
    /// B: mb_skip_flag and end_of_slice_flag. It codes no mb_qp_delta, so the next one's
    /// context sees prevMbAddr as skipped (9.3.3.1.1.5).
    pub(crate) fn skip_mb(&mut self, slice: SliceKind, a: &CtxEntry, b: &CtxEntry, last_in_slice: bool) {
        self.coder.code(|out| {
            skip_flag(out, slice, a, b, true);
            elements::end_of_slice_flag(out, last_in_slice);
        });
        self.prev_qp_delta_nonzero = false;
    }

    /// Partitions A and B of partition `part` of the current macroblock (6.4.11.7) as list
    /// `list` sees them.
    fn part_neighbours(&self, ctx: &SyntaxCtx, list: u8, part: u8) -> (PartNb, PartNb) {
        let p = self.partition.expect("ref_idx_lX and mvd_lX follow an inter mb_type");
        let r = p.rect(usize::from(part));
        ctx.part_neighbours(list, r.x, r.y)
    }
}

/// ctxIdxInc of a B slice's mb_type binIdx 0 (9.3.3.1.1.3): neighbours available and
/// neither B_Skip nor B_Direct_16x16.
fn b_inc0(ctx: &SyntaxCtx) -> u16 {
    let f = |n: Option<NbMb>| u16::from(n.is_some_and(|n| !matches!(n.kind, NbKind::Skip | NbKind::Direct)));
    f(ctx.mb_a()) + f(ctx.mb_b())
}

/// Macroblock A or B as mb_skip_flag's ctxIdxInc reads it: available, and skipped or not.
fn mb_nb(e: &CtxEntry) -> PartNb {
    if !e.available() {
        PartNb::Unavailable
    } else if e.flags & flag::SKIP != 0 {
        PartNb::Skip
    } else {
        PartNb::Intra
    }
}

/// mb_skip_flag in a slice of kind `slice` beside macroblocks A and B.
fn skip_flag(out: &mut Bins, slice: SliceKind, a: &CtxEntry, b: &CtxEntry, skipped: bool) {
    let offset = match slice {
        SliceKind::B { .. } => inter::MB_SKIP_B,
        SliceKind::I | SliceKind::P { .. } => inter::MB_SKIP_P,
    };
    inter::mb_skip_flag(out, offset, skipped, mb_nb(a), mb_nb(b));
}

impl EntropyWriter for Cabac {
    /// mb_skip_flag. A skipped macroblock codes no mb_qp_delta, so the next one's context
    /// sees prevMbAddr as P_Skip (9.3.3.1.1.5): `qp_delta_nonzero` stays false for `end_mb`.
    fn skip(&mut self, ctx: &SyntaxCtx, skipped: bool) {
        self.coder.code(|out| skip_flag(out, ctx.slice, ctx.a, ctx.b, skipped));
    }

    fn mb_type(&mut self, ctx: &SyntaxCtx, t: MbType) {
        self.partition = match t {
            MbType::P(p) => Some(p),
            MbType::B(_) => Some(Partition::P16x16),
            MbType::I4x4 | MbType::I16x16 { .. } => None,
        };
        let set = self.set;
        self.coder.code(|out| match (set, ctx.slice, t) {
            (InitSet::I, _, _) => elements::mb_type_i(out, ctx, t),
            (_, SliceKind::B { .. }, MbType::B(v)) => inter::mb_type_b_inter(out, v, b_inc0(ctx)),
            (_, SliceKind::B { .. }, _) => inter::mb_type_b_intra(out, t.i_slice_value(), b_inc0(ctx)),
            (InitSet::Inter(_), _, MbType::P(_)) => inter::mb_type_p_inter(out, t.p_slice_value()),
            (InitSet::Inter(_), _, _) => inter::mb_type_p_intra(out, t.i_slice_value()),
        });
    }

    fn sub_mb_type(&mut self, _ctx: &SyntaxCtx, _part: u8, t: u8) {
        self.coder.code(|out| inter::sub_mb_type_p(out, t));
    }

    fn ref_idx(&mut self, ctx: &SyntaxCtx, list: u8, part: u8, idx: u8) {
        let (a, b) = self.part_neighbours(ctx, list, part);
        self.coder.code(|out| inter::ref_idx(out, idx, a, b));
    }

    fn mvd(&mut self, ctx: &SyntaxCtx, list: u8, part: u8, mvd: Mv) {
        let (a, b) = self.part_neighbours(ctx, list, part);
        self.coder.code(|out| {
            inter::mvd(out, i32::from(mvd.x), 0, a, b);
            inter::mvd(out, i32::from(mvd.y), 1, a, b);
        });
    }

    fn transform_8x8_flag(&mut self, ctx: &SyntaxCtx, on: bool) {
        self.coder.code(|out| elements::transform_size_8x8_flag(out, ctx, on));
    }

    fn intra_pred(&mut self, ctx: &SyntaxCtx, modes: &IntraPredSyntax) {
        self.coder.code(|out| elements::intra_pred(out, ctx, modes));
    }

    fn cbp(&mut self, ctx: &SyntaxCtx, luma: u8, chroma: u8) {
        self.coder.code(|out| elements::cbp(out, ctx, luma, chroma));
    }

    fn qp_delta(&mut self, _ctx: &SyntaxCtx, delta: i8) {
        self.coder
            .code(|out| elements::mb_qp_delta(out, delta, self.prev_qp_delta_nonzero));
        self.qp_delta_nonzero = delta != 0;
    }

    fn residual(&mut self, ctx: &SyntaxCtx, blocks: &MbResidual) {
        let flags = CodedFlags::of(ctx);
        self.coder.code(|out| {
            blocks.for_each(|cat, blk, block| {
                let coded = block.sig != 0;
                if cat != BlockCat::Luma8x8 {
                    residual::coded_block_flag(out, cat, flags.inc(cat, blk), coded);
                }
                if coded {
                    out.coded_block(cat, block);
                }
            })
        });
    }

    fn end_mb(&mut self, last_in_slice: bool) {
        self.coder.code(|out| elements::end_of_slice_flag(out, last_in_slice));
        self.prev_qp_delta_nonzero = self.qp_delta_nonzero;
        self.qp_delta_nonzero = false;
    }

    fn finish(self) -> Vec<u8> {
        self.coder.finish()
    }
}
