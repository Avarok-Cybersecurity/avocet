//! One picture's coding as parts that a schedule may run in any order and on any thread
//! (design 2.6): each slice's analysis and entropy coding, and each macroblock's deblocking.
//! The parts read only the `PictureJob`; what each one writes is passed to it, so the borrow
//! checker proves them independent. `Sequential` (schedule.rs) is the reference schedule:
//! any other must give the same bytes (decision D2).

use super::core::FrameKind;
use super::slice::{CodedSlice, SliceCoder, SliceSpan};
use crate::analysis::{
    AnalysisParams, BParams, InterParams, LumaMode, MbCtx, MbDecision, MbOutcome, MbPixels, Neighbours, analyse_b_mb,
    analyse_mb, analyse_p_mb,
};
use crate::deblock::{self, SliceFilter};
use crate::frame::{Picture, Plane};
use crate::input::SourceFrame;
use crate::inter::mvpred::MotionNb;
use crate::inter::{BlockMotion, Mv};
use crate::params::{Deblock, Geometry};
use crate::ratecontrol::MIN_LOSSY_QP;
use crate::syntax::{PicParams, SeqParams, SliceHeader, SliceType};
use alloc::vec::Vec;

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
        for i in 0..span.mb_count {
            let ctx = self.mb_ctx(si, span.first_mb + i);
            let (done, rest) = decisions.split_at_mut(i);
            let out = self.analyse(&ctx, recon, done);
            store_mb(recon, &ctx, &out.recon);
            rest[0] = out.decision;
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
    /// `before` the decisions before it, as `mb_a_b` takes them.
    pub fn analyse(&self, ctx: &MbCtx, recon: &Picture, before: &[MbDecision]) -> MbOutcome {
        let nb = Neighbours::gather(recon, before, ctx);
        let mb = source_mb(self.src.picture(), ctx);
        match self.kind {
            FrameKind::Idr | FrameKind::I => analyse_mb(&nb, &mb, self.analysis),
            FrameKind::P => analyse_p_mb(&nb, &MotionNb::gather(before, ctx), &mb, &self.inter, self.analysis),
            FrameKind::B => {
                let mnb = [0, 1].map(|l| MotionNb::gather_list(before, ctx, l));
                let bp = BParams {
                    l0: self.inter,
                    l1: self.inter1,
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

    /// Whether the loop filter is on (disable_deblocking_filter_idc != 1).
    pub fn deblocks(&self) -> bool {
        self.deblock != Deblock::Off
    }

    /// The deblocking controls of the slices, in address order.
    pub fn filters(&self) -> Vec<SliceFilter<'_>> {
        self.slices
            .iter()
            .map(|s| SliceFilter::new(s.first_mb, self.deblock, &self.ref_ids).with_list1(&self.ref_ids1))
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
        deblock::deblock_mb(pic, y0, self.geo, decisions, filters, self.chroma_qp_offset, addr);
    }

    /// Deblocks the whole picture in macroblock order.
    pub fn deblock_picture(&self, pic: &mut Picture, decisions: &[MbDecision]) {
        deblock::deblock_picture(pic, self.geo, decisions, &self.filters(), self.chroma_qp_offset);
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

/// A record to size the decision storage with; every picture overwrites all of them.
pub(super) fn blank_decision() -> MbDecision {
    MbDecision {
        luma_mode: LumaMode::PSkip { mv: Mv::ZERO },
        chroma_mode: 0,
        qp: 0,
        luma_dc: [0; 16],
        luma: [[0; 16]; 16],
        chroma_dc: [[0; 4]; 2],
        chroma_ac: [[[0; 16]; 4]; 2],
    }
}

/// A macroblock without mb_qp_delta (P_Skip, or no residual and not Intra_16x16) has
/// QPY = QPY,PRED (7.4.5). Its coefficients are all zero, so its samples do not depend on
/// the QP; only deblocking and the next macroblock's QPY,PRED read it.
fn settle_qp(slice: &mut [MbDecision], slice_qp: u8) {
    let mut pred = slice_qp;
    for d in slice {
        if d.codes_qp_delta() {
            pred = d.qp;
        } else {
            d.qp = pred;
        }
    }
}

fn source_mb(pic: &Picture, ctx: &MbCtx) -> MbPixels {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    let mut mb = MbPixels {
        y: [0; 256],
        cb: [0; 64],
        cr: [0; 64],
    };
    // Fixed-size row copies (vector loads and stores in wasm, not calls).
    for (r, out) in mb.y.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        *out = pic.y.row(y + r)[x..x + 16].try_into().expect("16 samples");
    }
    let (cb, cr) = (mb.cb.as_chunks_mut::<8>().0, mb.cr.as_chunks_mut::<8>().0);
    for (r, (cb, cr)) in cb.iter_mut().zip(cr.iter_mut()).enumerate() {
        *cb = pic.cb.row(y / 2 + r)[x / 2..x / 2 + 8].try_into().expect("8 samples");
        *cr = pic.cr.row(y / 2 + r)[x / 2..x / 2 + 8].try_into().expect("8 samples");
    }
    mb
}

fn store_mb(pic: &mut Picture, ctx: &MbCtx, px: &MbPixels) {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    pic.y.put_block(x, y, 16, &px.y);
    let put = |p: &mut Plane, b: &[u8; 64]| p.put_block(x / 2, y / 2, 8, b);
    put(&mut pic.cb, &px.cb);
    put(&mut pic.cr, &px.cr);
}
