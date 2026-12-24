//! Slice layout (whole macroblock rows, as even as possible) and slice_layer_without_
//! partitioning_rbsp() (7.3.2.8, 7.3.4): header, macroblocks, trailing bits, coded with
//! CAVLC or CABAC as the picture parameter set says.

use crate::analysis::{MbCtx, MbDecision};
use crate::bitstream::BitWriter;
use crate::entropy::cabac::{Cabac, InitSet};
use crate::entropy::cavlc::Cavlc;
use crate::entropy::mb_layer::{self, MbLayerCfg};
use crate::entropy::{EntropyWriter, MbSummary, SliceKind, Summaries, SyntaxCtx};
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
    /// The summaries of the last row of macroblocks written, by column: the current
    /// macroblock's A and B are read here instead of derived again.
    row: Vec<Option<MbSummary>>,
}

#[derive(Debug)]
enum Coder {
    Cavlc(Cavlc),
    Cabac(Cabac),
}

impl SliceCoder {
    pub fn new(span: SliceSpan, slice: usize, header: &SliceHeader, sps: &SeqParams, pps: &PicParams) -> SliceCoder {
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
            slice,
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
            row: Vec::new(),
        }
    }

    /// Macroblocks written so far.
    pub fn coded(&self) -> usize {
        self.next
    }

    /// Writes the macroblocks of `decisions` (the slice's first ones, QPs settled) not yet
    /// written.
    pub fn code(&mut self, geo: &Geometry, decisions: &[MbDecision]) {
        assert!(
            decisions.len() <= self.mbs.span.mb_count,
            "more decisions than macroblocks in the slice"
        );
        let (mbs, from) = (&self.mbs, self.next);
        self.row.resize(geo.mb_width(), None);
        let row = &mut self.row;
        self.qp_pred = match &mut self.w {
            Coder::Cavlc(w) => macroblocks(w, mbs, geo, decisions, from, self.qp_pred, row),
            Coder::Cabac(w) => macroblocks(w, mbs, geo, decisions, from, self.qp_pred, row),
        };
        self.next = decisions.len().max(from);
    }

    /// The slice RBSP, once every macroblock is written.
    pub fn finish(self) -> CodedSlice {
        assert_eq!(
            self.next, self.mbs.span.mb_count,
            "one decision per macroblock of the slice"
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
    slice: usize,
    kind: SliceKind,
    cfg: MbLayerCfg,
}

/// Writes macroblocks `from..` of `decisions`; returns QPY,PRED for the one after them.
fn macroblocks<W: EntropyWriter>(
    w: &mut W,
    mbs: &Mbs,
    geo: &Geometry,
    decisions: &[MbDecision],
    from: usize,
    mut qp_pred: u8,
    row: &mut [Option<MbSummary>],
) -> u8 {
    let span = mbs.span;
    let width = geo.mb_width();
    for (i, d) in decisions.iter().enumerate().skip(from) {
        let ctx = MbCtx::new(geo, span.first_mb + i, span.first_mb, mbs.slice, d.qp);
        let col = (span.first_mb + i) % width;
        let sum = MbSummary::of(d);
        let coded = |c: usize| row[c].as_ref().expect("a neighbour in the slice was written before");
        let sums = Summaries {
            cur: &sum,
            a: ctx.avail.a.then(|| coded(col - 1)),
            b: ctx.avail.b.then(|| coded(col)),
        };
        let syn = SyntaxCtx::gather_with(mbs.kind, &decisions[..i], d, &ctx, &sums);
        let delta = i8::try_from(i32::from(d.qp) - i32::from(qp_pred)).expect("QP difference fits mb_qp_delta");
        mb_layer::write(d, &sum, &syn, w, mbs.cfg, delta, i + 1 == span.mb_count);
        row[col] = Some(sum);
        qp_pred = d.qp;
    }
    qp_pred
}
