//! The candidates of one macroblock coded whole, one after another, and the cheapest kept.

use super::{Rd, chroma, intra, residual};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{LumaMode, MbHead, TransformSize};
use crate::analysis::inter8::choose_transform;
use crate::analysis::neighbours::Neighbours;
use crate::analysis::state::{MbPixels, MbState, SourceMb};
use crate::transform::scale::chroma_qp;

/// `out` holds the cheapest macroblock tried so far, at cost `best`.
pub(super) struct Choice<'a> {
    rd: &'a Rd<'a>,
    src: &'a SourceMb,
    ap: &'a AnalysisParams,
    qp: u8,
    pub best: u64,
    trial: MbState,
    out: &'a mut MbState,
}

impl<'a> Choice<'a> {
    pub fn new(rd: &'a Rd, src: &'a SourceMb, ap: &'a AnalysisParams, qp: u8, out: &'a mut MbState) -> Choice<'a> {
        Choice {
            rd,
            src,
            ap,
            qp,
            best: u64::MAX,
            trial: MbState::new(),
            out,
        }
    }

    /// The cheapest macroblock so far.
    pub fn head(&self) -> &MbHead {
        &self.out.head
    }

    /// Keeps the trial if it is the cheapest; whether it was. The trial carries the row's
    /// contexts past it, so the cheapest one's need not be metered again.
    fn take(&mut self) -> bool {
        let mut after = self.trial.metered.take().unwrap_or_else(|| self.rd.contexts());
        let cost = self.rd.cost_after(self.src, &self.trial, &mut after);
        self.trial.metered = Some(after);
        let cheapest = cost < self.best;
        if cheapest {
            self.best = cost;
            core::mem::swap(&mut self.trial, self.out);
        }
        cheapest
    }

    /// `mode`, which codes no residual, with the prediction `pred`.
    pub fn skip(&mut self, mode: LumaMode, pred: &MbPixels) {
        self.trial.recon.clone_from(pred);
        self.trial.head = MbHead::new(mode, 0, self.qp);
        self.take();
    }

    /// The inter macroblock `mode`, whose prediction is `pred`, with each transform it may have,
    /// or with the one the estimate chooses (`RateDistortion::one_transform`).
    pub fn inter(&mut self, mode: LumaMode, pred: &MbPixels) {
        let estimated = || match TransformSize::may_be_8x8(&mode, self.ap) {
            true => choose_transform(&self.ap.kernels, &self.src.y, &pred.y),
            false => TransformSize::T4x4,
        };
        let only = self.rd.search.one_transform.then(estimated);
        self.inter_as(mode, pred, only);
    }

    /// The inter macroblock `mode` with the transform of the cheapest so far.
    pub fn inter_alike(&mut self, mode: LumaMode, pred: &MbPixels) {
        let size = if self.out.head.inter_8x8 {
            TransformSize::T8x8
        } else {
            TransformSize::T4x4
        };
        self.inter_as(mode, pred, Some(size));
    }

    fn inter_as(&mut self, mode: LumaMode, pred: &MbPixels, only: Option<TransformSize>) {
        self.trial.recon.clone_from(pred);
        let both = TransformSize::may_be_8x8(&mode, self.ap);
        let qpc = chroma_qp(self.qp, self.ap.chroma_qp_offset);
        self.trial.head = MbHead::new(mode, 0, self.qp);
        // Both transforms leave the same chroma.
        chroma::code(self.rd, self.src, self.qp, qpc, self.ap, &mut self.trial);
        for size in [TransformSize::T4x4, TransformSize::T8x8] {
            if only.map_or(size == TransformSize::T4x4 || both, |only| size == only) {
                self.trial.recon.y = pred.y;
                residual::luma(self.rd, self.src, self.qp, self.ap, size, &mut self.trial);
                if self.take() && size == TransformSize::T4x4 && both && only.is_none() {
                    self.trial.take_all_but_luma(self.out);
                }
            }
        }
    }

    /// The best intra macroblock; `i16` is `luma16::choose`'s answer.
    pub fn intra(&mut self, nb: &Neighbours, i16: (u8, u32)) {
        // Its own trials copy the macroblock, not contexts it will not read.
        let spare = self.trial.metered.take();
        intra::analyse(self.rd, nb, self.src, &self.ap.in_inter_picture(), i16, &mut self.trial);
        self.trial.metered = spare;
        self.take();
    }
}
