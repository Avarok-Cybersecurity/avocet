//! The rates a picture's macroblocks are decided by (`analysis::rd`), row by row.

use super::job::PictureJob;
use super::slice::kind_of;
use crate::analysis::rd::{RowRate, SliceRate};
use crate::analysis::{MbCtx, MbEntries, MbHead, MbState};
use crate::entropy::MbSummary;
use crate::entropy::cabac::InitSet;
use crate::entropy::mb_layer::MbLayerCfg;
use crate::params::Entropy;
use alloc::boxed::Box;

impl PictureJob<'_> {
    /// The rates of the row up to the macroblock at `ctx`, which travel in the state the row's
    /// macroblocks are analysed into; `None` where decisions do not use them.
    pub(super) fn row_rate(&self, ctx: &MbCtx, mb: &mut MbState) -> Option<Box<RowRate>> {
        // The macroblock before left its own.
        mb.metered = None;
        self.slice_rate().map(|slice| match mb.rate.take() {
            Some(rate) if ctx.mb_x > 0 => rate,
            _ => Box::new(RowRate::new(slice)),
        })
    }

    /// The context entries of an analysed macroblock as far as the analysis of its neighbours
    /// reads them: the residual's fields only where decisions use rates.
    pub fn entries(&self, head: &MbHead) -> MbEntries {
        let mut entries = MbEntries::of(head);
        if self.analysis.rd.is_some() {
            entries.coded(&MbSummary::of(head), head.is_i16x16());
        }
        entries
    }

    /// What the rates of its macroblocks depend on, where they decide by them.
    fn slice_rate(&self) -> Option<SliceRate> {
        let Entropy::Cabac { init_idc } = self.pps.entropy else {
            return None;
        };
        let kind = kind_of(self.slice_type);
        self.analysis.rd.map(|_| SliceRate {
            kind,
            set: InitSet::of(kind, init_idc),
            qp: self.qp,
            cfg: MbLayerCfg {
                transform_8x8_mode: self.pps.transform_8x8_mode,
            },
        })
    }
}
