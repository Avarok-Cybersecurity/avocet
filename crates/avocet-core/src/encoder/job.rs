//! One picture's coding as parts that a schedule may run in any order and on any thread
//! (design 2.6): each slice's analysis and entropy coding, and each macroblock's deblocking.
//! The parts read only the `PictureJob`; what each one writes is passed to it, so the borrow
//! checker proves them independent. `Sequential` (schedule.rs) is the reference schedule:
//! any other must give the same bytes (decision D2).

use super::core::FrameKind;
use super::mbs::{settle_qp, source_mb, store_mb};
use super::slice::{CodedSlice, SliceCoder, SliceSpan};
use crate::analysis::{
    AnalysisParams, BParams, InterParams, MbCtx, MbDecision, MbEntries, MbOutcome, MbPixels, NbRow, Neighbours, Window,
    analyse_b_mb, analyse_mb, analyse_p_mb,
};
use crate::deblock::{self, SliceFilter};
use crate::frame::{Picture, RefPicture};
use crate::input::SourceFrame;
use crate::inter::BlockMotion;
use crate::inter::mvpred::MotionNb;
use crate::params::{Deblock, Geometry};
use crate::ratecontrol::MIN_LOSSY_QP;
use crate::syntax::{PicParams, SeqParams, SliceHeader, SliceType};
use alloc::vec::Vec;

/// The most references a list holds (num_ref_idx_active_minus1 is at most 15).
const MAX_REFS: usize = 16;

/// Everything the parts of one picture read: parameters, source, references, the slice QP
/// with the AQ offsets, the slice layout and header fields.
#[derive(Debug)]
pub struct PictureJob<'a> {
    pub(super) geo: &'a Geometry,
    pub(super) sps: &'a SeqParams,
    pub(super) pps: &'a PicParams,
    pub(super) analysis: &'a AnalysisParams,
    pub(super) inter: InterParams<'a>,
    /// RefPicList1 (B pictures; empty otherwise) and the co-located motion of its first
    /// picture, by macroblock address.
    pub(super) inter1: InterParams<'a>,
    /// The weighted copy of RefPicList0[0] the search reads, where the slice weights it.
    pub(super) weighted: Option<&'a RefPicture>,
    pub(super) col: &'a [[BlockMotion; 4]],
    pub(super) poc_lsb: Option<u32>,
    pub(super) src: &'a SourceFrame,
    pub(super) kind: FrameKind,
    pub(super) slice_type: SliceType,
    pub(super) frame_num: u32,
    pub(super) qp: u8,
    pub(super) offsets: Option<&'a [i8]>,
    pub(super) slices: &'a [SliceSpan],
    pub(super) deblock: Deblock,
    /// Whether the picture is deblocked: it becomes a reference, or the caller reads every
    /// reconstruction (`Recon`). The stream is the same either way.
    pub(super) filtered: bool,
    pub(super) chroma_qp_offset: i8,
    /// RefPicList0 as picture identities (8.7.2.1, NOTE 1).
    pub(super) ref_ids: Vec<u32>,
    pub(super) ref_ids1: Vec<u32>,
}

impl PictureJob<'_> {
    pub fn geometry(&self) -> &Geometry {
        self.geo
    }

    /// The slices in address order (whole macroblock rows).
    pub fn slices(&self) -> &[SliceSpan] {
        self.slices
    }

    /// Analyses slice `si` into `recon` and `decisions` (the slice's macroblocks, in order),
    /// settles their QPs and codes the slice: `analyse` and `store` for every macroblock in
    /// order, then `settle` and `write`. Analysis reads only the slice's own rows of `recon`
    /// (neighbours outside the slice are unavailable, 6.4.11), so `recon` may be any picture
    /// whose rows of this slice nothing else writes meanwhile.
    pub fn code_slice(&self, si: usize, recon: &mut Picture, decisions: &mut [MbDecision]) -> CodedSlice {
        let span = self.slices[si];
        assert_eq!(
            decisions.len(),
            span.mb_count,
            "one decision per macroblock of the slice"
        );
        let mut row = NbRow::new(self.geo.mb_width());
        for (i, d) in decisions.iter_mut().enumerate() {
            let ctx = self.mb_ctx(si, span.first_mb + i);
            let out = self.analyse(&ctx, recon, &row.window(&ctx));
            store_mb(recon, &ctx, &out.recon);
            row.store(ctx.mb_x, &MbEntries::of(&out.decision));
            *d = out.decision;
        }
        self.settle(decisions);
        self.write(si, decisions)
    }

    /// The context of macroblock `addr` of slice `si`: AQ moves a lossy QP within 1..=51;
    /// without AQ the frame QP is every macroblock's.
    pub fn mb_ctx(&self, si: usize, addr: usize) -> MbCtx {
        let qp = self.offsets.map_or(self.qp, |o| {
            (i32::from(self.qp) + i32::from(o[addr])).clamp(i32::from(MIN_LOSSY_QP), 51) as u8
        });
        MbCtx::new(self.geo, addr, self.slices[si].first_mb, si, qp)
    }

    /// Analyses one macroblock. `recon` holds the constructed (not deblocked) samples of its
    /// available neighbours: the last line of the row above and, to its left, its own row;
    /// `win` its neighbour window (`NbRow` walked in address order with the entries of the
    /// macroblocks before it, `MbEntries::of`).
    pub fn analyse(&self, ctx: &MbCtx, recon: &Picture, win: &Window) -> MbOutcome {
        self.analyse_with(ctx, recon, win, (self.inter.refs, self.inter1.refs))
    }

    /// `analyse` predicting from the pictures `l0` and `l1` (the picture's lists, in order)
    /// instead of those the job was made with: a driver that codes a picture while its
    /// references are still being constructed lends them macroblock by macroblock.
    pub fn analyse_with(
        &self,
        ctx: &MbCtx,
        recon: &Picture,
        win: &Window,
        (l0, l1): (&[&RefPicture], &[&RefPicture]),
    ) -> MbOutcome {
        let nb = Neighbours::from_window(recon, win, ctx);
        let mb = source_mb(self.src.picture(), ctx);
        assert_eq!(
            self.weighted.is_some(),
            !self.inter.weights.is_none(),
            "a weighted slice's search reads the weighted copy"
        );
        let mut lent: [&RefPicture; MAX_REFS];
        let search = match self.weighted {
            None => l0,
            Some(w) => {
                lent = [w; MAX_REFS];
                lent[1..l0.len()].copy_from_slice(&l0[1..]);
                &lent[..l0.len()]
            }
        };
        let (inter, inter1) = (
            InterParams {
                refs: l0,
                search,
                ..self.inter
            },
            InterParams {
                refs: l1,
                search: l1,
                ..self.inter1
            },
        );
        match self.kind {
            FrameKind::Idr | FrameKind::I => analyse_mb(&nb, &mb, self.analysis),
            FrameKind::P => analyse_p_mb(&nb, &MotionNb::from_window(win, 0), &mb, &inter, self.analysis),
            FrameKind::B => {
                let mnb = [0, 1].map(|l| MotionNb::from_window(win, l));
                let bp = BParams {
                    l0: inter,
                    l1: inter1,
                    col: self.col,
                };
                analyse_b_mb(&nb, [&mnb[0], &mnb[1]], &mb, &bp, self.analysis)
            }
        }
    }

    /// Writes a macroblock's constructed samples into `recon`.
    pub fn store(&self, recon: &mut Picture, ctx: &MbCtx, px: &MbPixels) {
        store_mb(recon, ctx, px);
    }

    /// Gives a slice's macroblocks without mb_qp_delta the QP they have (`settle_qp`), once
    /// the whole slice is analysed.
    pub fn settle(&self, decisions: &mut [MbDecision]) {
        settle_qp(decisions, self.qp);
    }

    /// `settle` for a run of a slice's macroblocks that follows `prev` (`None` at the
    /// slice's start): the QP a macroblock without mb_qp_delta gets is its predecessor's.
    pub fn settle_after(&self, run: &mut [MbDecision], prev: Option<&MbDecision>) {
        settle_qp(run, prev.map_or(self.qp, |d| d.qp));
    }

    /// Codes slice `si` from its settled `decisions`.
    pub fn write(&self, si: usize, decisions: &[MbDecision]) -> CodedSlice {
        let mut coder = self.slice_coder(si);
        coder.code(self.geo, decisions);
        coder.finish()
    }

    /// A coder for slice `si` that takes its macroblocks as they become available.
    pub fn slice_coder(&self, si: usize) -> SliceCoder {
        let header = SliceHeader {
            first_mb: self.slices[si].first_mb as u32,
            slice_type: self.slice_type,
            frame_num: self.frame_num,
            poc_lsb: self.poc_lsb,
            qp: self.qp,
            deblock: self.deblock,
            weights: self.inter.weights,
        };
        SliceCoder::new(self.slices[si], si, &header, self.sps, self.pps)
    }

    /// Whether the picture is deblocked: the loop filter is on (disable_deblocking_filter_idc
    /// != 1) and the picture is `filtered`.
    pub fn deblocks(&self) -> bool {
        self.filtered && self.deblock != Deblock::Off
    }

    /// The deblocking controls of the slices, in address order: the filter off in every slice
    /// of a picture that is not `filtered` (every schedule deblocks through these).
    pub fn filters(&self) -> Vec<SliceFilter<'_>> {
        let deblock = if self.filtered { self.deblock } else { Deblock::Off };
        self.slices
            .iter()
            .map(|s| SliceFilter::new(s.first_mb, deblock, &self.ref_ids).with_list1(&self.ref_ids1))
            .collect()
    }

    /// Deblocks macroblock `addr` of a picture or strip (`deblock::deblock_mb`); `decisions`
    /// cover every macroblock of the picture.
    pub fn deblock_mb(
        &self,
        pic: &mut Picture,
        y0: usize,
        filters: &[SliceFilter],
        decisions: &[MbDecision],
        addr: usize,
    ) {
        let k = &self.analysis.kernels;
        deblock::deblock_mb(pic, y0, self.geo, decisions, filters, self.chroma_qp_offset, addr, k);
    }

    /// Deblocks the whole picture in macroblock order.
    pub fn deblock_picture(&self, pic: &mut Picture, decisions: &[MbDecision]) {
        let (k, filters) = (&self.analysis.kernels, self.filters());
        deblock::deblock_picture(pic, self.geo, decisions, &filters, self.chroma_qp_offset, k);
    }
}

/// `decisions`, one per macroblock of the picture, cut into the slices' parts in order.
pub fn split_slices<'d>(spans: &[SliceSpan], mut decisions: &'d mut [MbDecision]) -> Vec<&'d mut [MbDecision]> {
    let mut parts = Vec::with_capacity(spans.len());
    for span in spans {
        let (part, rest) = decisions.split_at_mut(span.mb_count);
        parts.push(part);
        decisions = rest;
    }
    assert!(decisions.is_empty(), "the slices cover the picture");
    parts
}
