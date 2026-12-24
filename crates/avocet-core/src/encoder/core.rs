//! `CoreEncoder`: validated parameters, the derived parameter sets, the reference buffer, the
//! rate controller and keyframe planner, and the frame-level state (frame_num, idr_pic_id).
//! The rate-control loop is in `drive.rs`, the coding of one picture in `frame.rs`.

use super::job::blank_decision;
use super::reorder::Reorder;
use super::slice::{self, SliceSpan};
use super::stats::FrameSummary;
use crate::analysis::{AnalysisParams, MbDecision};
use crate::bitstream::{NalBuffer, NalUnitType};
use crate::entropy::cavlc::MAX_LEVEL;
use crate::frame::{Dpb, Picture, RefPicture};
use crate::inter::MvLimits;
use crate::kernels::Kernels;
use crate::params::{ConfigError, Geometry, Params, level_of};
use crate::ratecontrol::{KeyframePlanner, LowRes, RateController};
use crate::syntax::{PicParams, SeqParams, sei};
use crate::transform::bypass::COEFF_MAX;
use alloc::vec::Vec;

/// What a frame is coded as: an IDR picture of I slices, a non-IDR picture of I slices (a
/// scene cut closer than min-keyint to the last IDR), a picture of P slices that predicts
/// from the reference buffer, or a non-reference picture of B slices that predicts from the
/// references before and after it in output order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Idr,
    I,
    P,
    B,
}

#[derive(Clone, Debug)]
pub struct EncodedFrame {
    pub nals: NalBuffer,
    pub kind: FrameKind,
    /// The slice QP rate control chose for the frame (macroblocks vary around it with AQ).
    pub qp: u8,
    pub summary: FrameSummary,
}

#[derive(Debug)]
pub struct CoreEncoder {
    pub(super) params: Params,
    pub(super) geo: Geometry,
    pub(super) sps: SeqParams,
    pub(super) pps: PicParams,
    pub(super) analysis: AnalysisParams,
    pub(super) limits: MvLimits,
    pub(super) slices: Vec<SliceSpan>,
    pub(super) recon: Picture,
    pub(super) dpb: Dpb,
    /// Storage of references that left the buffer, reused for the next ones.
    pub(super) spare: Vec<RefPicture>,
    /// The decision record of every macroblock of the picture being coded (storage reused
    /// from picture to picture, cut into one part per slice).
    pub(super) decisions: Vec<MbDecision>,
    pub(super) idr_pic_id: u32,
    pub(super) frame_num: u32,
    pub(super) next_ref_id: u32,
    pub(super) sei_sent: bool,
    pub(super) rc: RateController,
    pub(super) keyframes: KeyframePlanner,
    /// The half-resolution luma of the previous source frame (the scene-cut and P costs).
    pub(super) prev_lowres: Option<LowRes>,
    /// Frames waiting for the anchor that follows them to be coded (B pictures).
    pub(super) reorder: Reorder,
    /// The weighted copy of RefPicList0[0] that a weighted P picture's search reads
    /// (storage reused from picture to picture).
    pub(super) weighted: Option<RefPicture>,
}

impl CoreEncoder {
    /// An encoder for `params` whose block kernels are `kernels` (chosen once by the caller,
    /// e.g. `Kernels::new(Isa::detect())`; the stream does not depend on the choice).
    pub fn new(params: Params, kernels: Kernels) -> Result<CoreEncoder, ConfigError> {
        let geo = params.validate()?;
        let level = level_of(&params, &geo)?;
        let sps = SeqParams::derive(&params, &geo, level);
        let pps = PicParams::derive(&params);
        let analysis = AnalysisParams {
            intra4x4: params.intra4x4 && (params.lossless_intra4x4 || !sps.transform_bypass),
            intra8x8: params.transform8x8 && params.intra8x8,
            chroma_qp_offset: params.chroma_qp_offset,
            max_level: if sps.profile.limits_level_prefix() {
                MAX_LEVEL
            } else {
                COEFF_MAX
            },
            transform_bypass: sps.transform_bypass,
            kernels,
        };
        let slices = slice::layout(&geo, usize::from(params.slices.get()));
        let recon = Picture::new(&geo);
        let dpb = Dpb::new(params.dpb_frames(), sps.log2_max_frame_num);
        let rc = RateController::new(&params);
        let keyframes = KeyframePlanner::new(&params);
        Ok(CoreEncoder {
            limits: MvLimits::for_level(level.max_vmvr),
            params,
            geo,
            sps,
            pps,
            analysis,
            slices,
            recon,
            dpb,
            spare: Vec::new(),
            decisions: alloc::vec![blank_decision(); geo.mb_count()],
            idr_pic_id: 0,
            frame_num: 0,
            next_ref_id: 0,
            sei_sent: false,
            rc,
            keyframes,
            prev_lowres: None,
            reorder: Reorder::new(),
            weighted: None,
        })
    }

    pub fn geometry(&self) -> &Geometry {
        &self.geo
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    pub fn seq_params(&self) -> &SeqParams {
        &self.sps
    }

    /// SPS, PPS and the SEI, as they precede the first IDR picture.
    pub fn headers(&self, out: &mut NalBuffer) {
        out.push(3, NalUnitType::Sps, &self.sps.rbsp(), true);
        out.push(3, NalUnitType::Pps, &self.pps.rbsp(), false);
        out.push(0, NalUnitType::Sei, &sei::rbsp(&self.params), false);
    }

    /// The constructed picture of the last frame, after deblocking (what a decoder outputs,
    /// before cropping).
    pub fn reconstruction(&self) -> &Picture {
        &self.recon
    }

    /// Access units that underflowed the VBV because even QP 51 did not fit (0 unless the
    /// buffer is smaller than an access unit at QP 51).
    pub fn vbv_violations(&self) -> u32 {
        self.rc.vbv_violations()
    }
}
