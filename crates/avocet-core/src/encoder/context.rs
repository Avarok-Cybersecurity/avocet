//! What every picture of a stream reads and nothing changes: the validated parameters, the
//! parameter sets derived from them, the analysis knobs, the vector limits and the slice
//! layout. `CoreEncoder` shares it (`Arc`) with whoever codes its pictures, so a driver can
//! code several pictures at once on other threads (design 20) while the encoder plans the
//! next ones; coding a picture is a function of the `Context`, a `FrameTask`, its QP and its
//! reference pictures only.

use super::job::PictureJob;
use super::recon::Recon;
use super::schedule::Schedule;
use super::slice::{self, CodedSlice, SliceSpan};
use super::stats::FrameSummary;
use super::task::FrameTask;
use crate::analysis::weights::search_copy;
use crate::analysis::{AnalysisParams, InterParams, MbRecord, aq};
use crate::bitstream::{NalBuffer, NalUnitType};
use crate::entropy::cabac::stuffing::cabac_zero_words;
use crate::entropy::cavlc::MAX_LEVEL;
use crate::frame::{Picture, RefPicture};
use crate::input::SourceFrame;
use crate::inter::MvLimits;
use crate::inter::weight::PredWeights;
use crate::kernels::Kernels;
use crate::params::{ConfigError, Entropy, Geometry, Keyint, Params, level_of};
use crate::ratecontrol::{FrameCost, LowRes, RateController, frame_cost, reads_inter_costs};
use crate::syntax::{PicParams, SeqParams, SliceType, aud, sei};
use crate::transform::bypass::COEFF_MAX;
use alloc::vec::Vec;
use core::num::NonZeroU32;

#[derive(Debug)]
pub struct Context {
    pub(super) params: Params,
    pub(super) geo: Geometry,
    pub(super) sps: SeqParams,
    pub(super) pps: PicParams,
    pub(super) analysis: AnalysisParams,
    pub(super) limits: MvLimits,
    pub(super) slices: Vec<SliceSpan>,
    /// The AQ strength the rate mode applies (CRF and ABR only).
    pub(super) aq_strength_x100: Option<u16>,
    /// Whether anything reads the lookahead's inter costs (`ratecontrol::reads_inter_costs`).
    pub(super) reads_inter_costs: bool,
    pub(super) recon: Recon,
}

impl Context {
    pub(super) fn new(params: Params, kernels: Kernels, recon: Recon) -> Result<Context, ConfigError> {
        let geo = params.validate()?;
        let level = level_of(&params, &geo)?;
        let sps = SeqParams::derive(&params, &geo, level);
        let pps = PicParams::derive(&params);
        let analysis = AnalysisParams {
            intra4x4: params.intra4x4 && (params.lossless_intra4x4 || !sps.transform_bypass),
            transform_8x8_mode: params.transform8x8,
            intra8x8: params.transform8x8 && params.intra8x8,
            inter8x8: params.transform8x8 && params.inter8x8,
            intra_nxn_inter: params.intra_nxn_inter,
            metric: params.decision_metric,
            rd: params
                .rd
                .filter(|_| !sps.transform_bypass && matches!(params.entropy, Entropy::Cabac { .. })),
            chroma_qp_offset: params.chroma_qp_offset,
            max_level: if sps.profile.limits_level_prefix() {
                MAX_LEVEL
            } else {
                COEFF_MAX
            },
            transform_bypass: sps.transform_bypass,
            kernels,
        };
        Ok(Context {
            limits: MvLimits::for_level(level.max_vmvr),
            slices: slice::layout(&geo, usize::from(params.slices.get())),
            aq_strength_x100: RateController::new(&params).aq_strength_x100(),
            reads_inter_costs: reads_inter_costs(&params),
            recon,
            params,
            geo,
            sps,
            pps,
            analysis,
        })
    }

    pub fn geometry(&self) -> &Geometry {
        &self.geo
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    pub fn kernels(&self) -> &Kernels {
        &self.analysis.kernels
    }

    /// The AQ offsets of `src`'s macroblocks, where the rate mode applies AQ.
    pub fn aq_offsets(&self, src: &SourceFrame) -> Option<Vec<i8>> {
        self.aq_strength_x100
            .map(|s| aq::offsets(&src.summary().luma, &self.geo, s))
    }

    /// The half-resolution picture of `src`, which the lookahead costs are computed from.
    pub fn lowres(&self, src: &SourceFrame) -> LowRes {
        LowRes::new(&src.picture().y, self.reads_inter_costs, &self.analysis.kernels)
    }

    /// The previous frame's half-resolution picture as the costs read it: none where nothing
    /// reads an inter cost (`ratecontrol::reads_inter_costs`), or in a keyint-1 stream, where
    /// every frame is an IDR picture.
    pub fn cost_prev<'p>(&self, prev: Option<&'p LowRes>) -> Option<&'p LowRes> {
        prev.filter(|_| self.reads_inter_costs && self.params.keyint != Keyint::Frames(NonZeroU32::MIN))
    }

    /// The lookahead costs of `cur` after `prev` (`ratecontrol::frame_cost`).
    pub fn cost(&self, cur: &LowRes, prev: Option<&LowRes>) -> FrameCost {
        frame_cost(cur, self.cost_prev(prev), self.kernels())
    }

    /// The parts of `task`'s picture at slice QP `qp`, predicting from `l0` and `l1` (its
    /// RefPicList0 and RefPicList1 resolved to pictures; empty when the caller hands the
    /// pictures to each macroblock's analysis itself, `PictureJob::analyse_with`). `weighted`
    /// is the weighted copy of RefPicList0[0] (`analysis::weights::weighted_copy`) where the
    /// task has weights and the job analyses; `None` otherwise.
    #[allow(clippy::too_many_arguments)]
    pub fn job<'a>(
        &'a self,
        task: &'a FrameTask,
        qp: u8,
        offsets: Option<&'a [i8]>,
        l0: &'a [&'a RefPicture],
        l1: &'a [&'a RefPicture],
        weighted: Option<&'a RefPicture>,
    ) -> PictureJob<'a> {
        let inter = |refs: &'a [&'a RefPicture],
                     scroll: &'a [crate::inter::Mv],
                     near: &'a [crate::inter::Mv],
                     weights: PredWeights| InterParams {
            refs,
            search: refs,
            weights,
            motion: self.params.motion,
            scroll,
            near,
            limits: self.limits,
        };
        PictureJob {
            geo: &self.geo,
            sps: &self.sps,
            pps: &self.pps,
            analysis: &self.analysis,
            inter: inter(l0, &task.scroll0, &task.near[0], task.weights),
            inter1: inter(l1, &task.scroll1, &task.near[1], PredWeights::NONE),
            weighted,
            col: l1.first().map_or(&[], |r| &r.col[..]),
            poc_lsb: self
                .sps
                .log2_max_poc_lsb
                .map(|bits| task.poc.rem_euclid(1 << bits) as u32),
            src: &task.src,
            kind: task.kind,
            slice_type: task.slice_type(),
            frame_num: task.frame_num,
            qp,
            offsets,
            slices: &self.slices,
            deblock: self.params.deblock,
            filtered: task.becomes.is_some() || self.recon == Recon::Every,
            chroma_qp_offset: self.params.chroma_qp_offset,
            ref_ids: task.l0.iter().map(|r| r.id).collect(),
            ref_ids1: task.l1.iter().map(|r| r.id).collect(),
        }
    }

    /// Codes `task` at slice QP `qp` from the pictures of its lists, with the parts run as
    /// `sched` runs them, into the access unit; `recon` and `records` (one per macroblock)
    /// receive the picture and its records, `weighted` the weighted copy of RefPicList0[0]
    /// if the task has weights (storage reused from picture to picture).
    #[allow(clippy::too_many_arguments)]
    pub fn code<S: Schedule>(
        &self,
        task: &FrameTask,
        qp: u8,
        offsets: Option<&[i8]>,
        (l0, l1): (&[&RefPicture], &[&RefPicture]),
        sched: &mut S,
        recon: &mut Picture,
        records: &mut [MbRecord],
        weighted: &mut Option<RefPicture>,
    ) -> (NalBuffer, FrameSummary) {
        assert_eq!(l0.len(), task.l0.len(), "RefPicList0 resolved");
        assert_eq!(l1.len(), task.l1.len(), "RefPicList1 resolved");
        let copy = search_copy(&task.weights, l0, weighted);
        let job = self.job(task, qp, offsets, l0, l1, copy);
        let coded = sched.code(&job, recon, records);
        self.assemble(task, coded, records)
    }

    /// The access unit of `task` from its coded slices (address order) and its records: the
    /// AUD, the parameter sets and SEI before an IDR picture, the slices, the CABAC stuffing.
    pub fn assemble(
        &self,
        task: &FrameTask,
        coded: Vec<CodedSlice>,
        records: &[MbRecord],
    ) -> (NalBuffer, FrameSummary) {
        use super::core::FrameKind;
        let mut nals = NalBuffer::new();
        if self.params.aud {
            let primary_pic_type = match task.kind {
                FrameKind::Idr | FrameKind::I => aud::PRIMARY_PIC_TYPE_I,
                FrameKind::P => aud::PRIMARY_PIC_TYPE_P,
                FrameKind::B => aud::PRIMARY_PIC_TYPE_B,
            };
            nals.push(0, NalUnitType::Aud, &aud::rbsp(primary_pic_type), true);
        }
        if task.kind == FrameKind::Idr {
            nals.push(3, NalUnitType::Sps, &self.sps.rbsp(), nals.is_empty());
            nals.push(3, NalUnitType::Pps, &self.pps.rbsp(), false);
            if task.with_sei {
                nals.push(0, NalUnitType::Sei, &sei::rbsp(&self.params), false);
            }
        }
        let (nal_type, ref_idc) = match task.slice_type() {
            SliceType::Idr { .. } => (NalUnitType::IdrSlice, 3),
            SliceType::I | SliceType::P { .. } => (NalUnitType::NonIdrSlice, 2),
            SliceType::B { .. } => (NalUnitType::NonIdrSlice, 0),
        };
        // Start codes are not part of the NAL units whose bytes the CABAC bound counts.
        let mut nal_bytes = 0;
        for c in &coded {
            // The first NAL unit of an access unit takes the 4-byte start code (B.1.2).
            let first = nals.is_empty();
            nals.push(ref_idc, nal_type, &c.rbsp, first);
            let framed = nals.spans().last().expect("just pushed").len;
            nal_bytes += framed - if first { 4 } else { 3 };
        }
        if matches!(self.params.entropy, Entropy::Cabac { .. }) {
            let bins = coded.iter().map(|c| c.bins).sum();
            nals.append_zero_words(cabac_zero_words(bins, self.geo.mb_count(), nal_bytes));
        }
        (nals, FrameSummary::of(records))
    }
}
