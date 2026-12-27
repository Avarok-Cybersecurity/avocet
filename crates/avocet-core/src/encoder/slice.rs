//! Slice layout (whole macroblock rows, as even as possible) and slice_layer_without_
//! partitioning_rbsp() (7.3.2.8, 7.3.4): header, macroblocks, trailing bits, coded with
//! CAVLC or CABAC as the picture parameter set says.

use crate::analysis::{MbCtx, MbEntries, MbState, Window};
use crate::bitstream::BitWriter;
use crate::entropy::cabac::{Cabac, InitSet};
use crate::entropy::cavlc::Cavlc;
use crate::entropy::mb_layer::{self, MbLayerCfg};
use crate::entropy::{EntropyWriter, MbSummary, SliceKind, SyntaxCtx};
use crate::params::{Entropy, Geometry};
use crate::syntax::{PicParams, SeqParams, SliceHeader, SliceType};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceSpan {
    pub first_mb: usize,
    pub mb_count: usize,
}

/// `count` slices of whole rows; slice i starts at row floor(i * rows / count).
pub fn layout(geo: &Geometry, count: usize) -> Vec<SliceSpan> {
    let rows = geo.mb_height();
    assert!((1..=rows).contains(&count), "slice count {count} outside 1..={rows}");
    let start = |i: usize| i * rows / count * geo.mb_width();
    (0..count)
        .map(|i| SliceSpan {
            first_mb: start(i),
            mb_count: start(i + 1) - start(i),
        })
        .collect()
}

/// One slice RBSP and the bins CABAC coded in it (0 for CAVLC).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodedSlice {
    pub rbsp: Vec<u8>,
    pub bins: u64,
}

/// A slice being written: the header first, then its macroblocks in order as they become
/// available, then the trailing bits. CABAC initialises from the I set for I slices and
/// from cabac_init_idc's set for P.
#[derive(Debug)]
pub struct SliceCoder {
    mbs: Mbs,
    w: Coder,
    /// QPY,PRED of the next macroblock: the slice QP, then the last one's QPY.
    qp_pred: u8,
    /// Macroblocks written.
    next: usize,
}

#[derive(Debug)]
enum Coder {
    Cavlc(Cavlc),
    Cabac(Cabac),
}

impl SliceCoder {
    pub fn new(span: SliceSpan, header: &SliceHeader, sps: &SeqParams, pps: &PicParams) -> SliceCoder {
        let mut bits = BitWriter::new();
        header.write(&mut bits, sps, pps);
        let kind = match header.slice_type {
            SliceType::Idr { .. } | SliceType::I => SliceKind::I,
            SliceType::P { num_ref_idx_active } => SliceKind::P { num_ref_idx_active },
            SliceType::B { l0, l1 } => SliceKind::B { l0, l1 },
        };
        let w = match pps.entropy {
            Entropy::Cavlc => Coder::Cavlc(Cavlc::new(bits)),
            Entropy::Cabac { init_idc } => {
                let set = match kind {
                    SliceKind::I => InitSet::I,
                    SliceKind::P { .. } | SliceKind::B { .. } => InitSet::Inter(init_idc),
                };
                Coder::Cabac(Cabac::new(bits, set, header.qp))
            }
        };
        let mbs = Mbs {
            span,
            kind,
            cfg: MbLayerCfg {
                transform_8x8_mode: pps.transform_8x8_mode,
            },
        };
        SliceCoder {
            mbs,
            w,
            qp_pred: header.qp,
            next: 0,
        }
    }

    /// Writes the slice's next macroblock, `mb` at `ctx` with the neighbours of `win`
    /// (entries as this returns them), its QP settled first (`MbHead::settle`); returns its
    /// context entries, complete.
    pub fn code(&mut self, ctx: &MbCtx, win: &Window, mb: &mut MbState) -> MbEntries {
        assert!(self.next < self.mbs.span.mb_count, "the slice has no more macroblocks");
        mb.head.settle(self.qp_pred);
        let delta =
            i8::try_from(i32::from(mb.head.qp) - i32::from(self.qp_pred)).expect("QP difference fits mb_qp_delta");
        (self.qp_pred, self.next) = (mb.head.qp, self.next + 1);
        debug_assert_eq!(self.mbs.span.first_mb + self.next, ctx.addr + 1, "in address order");
        let last = self.next == self.mbs.span.mb_count;
        if mb.head.is_skip() {
            assert!(delta == 0, "a skipped macroblock keeps QPY,PRED");
            match &mut self.w {
                Coder::Cavlc(w) => w.count_skip(),
                Coder::Cabac(w) => w.skip_mb(self.mbs.kind, win.a, win.b, last),
            }
            // Its residual fields are zero already.
            return MbEntries::of(&mb.head);
        }
        match &mut self.w {
            Coder::Cavlc(w) => macroblock(w, &self.mbs, win, mb, delta, last),
            Coder::Cabac(w) => macroblock(w, &self.mbs, win, mb, delta, last),
        }
    }

    /// The slice RBSP, once every macroblock is written.
    pub fn finish(self) -> CodedSlice {
        assert_eq!(
            self.next, self.mbs.span.mb_count,
            "every macroblock of the slice is written"
        );
        match self.w {
            Coder::Cavlc(w) => CodedSlice {
                rbsp: w.finish(),
                bins: 0,
            },
            Coder::Cabac(w) => {
                let bins = w.bins();
                CodedSlice { rbsp: w.finish(), bins }
            }
        }
    }
}

#[derive(Debug)]
struct Mbs {
    span: SliceSpan,
    kind: SliceKind,
    cfg: MbLayerCfg,
}

fn macroblock<W: EntropyWriter>(w: &mut W, mbs: &Mbs, win: &Window, mb: &MbState, delta: i8, last: bool) -> MbEntries {
    let sum = MbSummary::of(&mb.head);
    let syn = SyntaxCtx::from_window(mbs.kind, win, &mb.head, &sum);
    mb_layer::write(mb, &sum, &syn, w, mbs.cfg, delta, last);
    let mut entries = MbEntries::of(&mb.head);
    entries.coded(&sum, mb.head.is_i16x16());
    entries
}
