//! `CoreEncoder`: the stream's `Context` (parameters and what derives from them), the
//! planning state (reference buffer by identity, frame_num, idr_pic_id, keyframe planner,
//! reordering; task.rs), the rate controller, and the samples of the references it codes
//! from. The rate-control loop is in `drive.rs`, the coding of one picture in `context.rs`.

use super::context::Context;
use super::recon::Recon;
use super::reorder::Reorder;
use super::stats::FrameSummary;
use crate::analysis::MbRecord;
use crate::bitstream::{NalBuffer, NalUnitType};
use crate::frame::{Dpb, Picture, RefMeta, RefPicture};
use crate::input::SourceFrame;
use crate::kernels::Kernels;
use crate::params::{ConfigError, Geometry, Params};
use crate::ratecontrol::{KeyframePlanner, LowRes, RateController};
use crate::syntax::{SeqParams, sei};
use alloc::sync::Arc;
use alloc::vec::Vec;

/// What a frame is coded as: an IDR picture of I slices, a non-IDR picture of I slices (a
/// scene cut closer than min-keyint to the last IDR), a picture of P slices that predicts
/// from the reference buffer, or a picture of B slices that predicts from the references
/// before and after it in output order (a reference itself only as a run's middle picture
/// with `Params::b_reference`).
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
    /// What every picture reads (shared with drivers that code pictures elsewhere).
    pub(super) ctx: Arc<Context>,
    pub(super) recon: Picture,
    /// The samples of the references `push` codes from (by `RefPicture::id`); planning's
    /// buffer (`dpb`) holds their identities.
    pub(super) store: Vec<RefPicture>,
    /// Storage of references that left the buffer, reused for the next ones.
    pub(super) spare: Vec<RefPicture>,
    /// The half-sample planes' intermediate row (`interp::half_planes`), kept.
    pub(super) half_scratch: Vec<i16>,
    /// Source frames' storage no task holds any more, for the caller's next frames
    /// (`source_storage`).
    pub(super) sources: Vec<Picture>,
    /// The record of every macroblock of the picture being coded (storage reused
    /// from picture to picture, cut into one part per slice).
    pub(super) records: Vec<MbRecord>,
    pub(super) dpb: Dpb<RefMeta>,
    pub(super) idr_pic_id: u32,
    pub(super) frame_num: u32,
    pub(super) next_ref_id: u32,
    /// The next picture's position in coding order.
    pub(super) next_seq: u64,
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
    /// The source of the reference planned last (its identity and samples): RefPicList0[0]
    /// of the next P picture, which its weights are estimated against.
    pub(super) last_ref_src: Option<(u32, Arc<SourceFrame>)>,
    /// The middle reference B picture planning holds until the next anchor marks it unused
    /// (`Params::b_reference`; marking.rs).
    pub(super) held_b: Option<RefMeta>,
}

impl CoreEncoder {
    /// An encoder for `params` whose block kernels are `kernels` (chosen once by the caller,
    /// e.g. `Kernels::new(Isa::detect())`) and which deblocks the pictures `recon` names; the
    /// stream depends on neither choice.
    pub fn new(params: Params, kernels: Kernels, recon: Recon) -> Result<CoreEncoder, ConfigError> {
        let ctx = Context::new(params, kernels, recon)?;
        let geo = ctx.geo;
        Ok(CoreEncoder {
            recon: Picture::new(&geo),
            store: Vec::new(),
            spare: Vec::new(),
            half_scratch: Vec::new(),
            sources: Vec::new(),
            records: alloc::vec![MbRecord::BLANK; geo.mb_count()],
            dpb: Dpb::new(ctx.params.dpb_frames(), ctx.sps.log2_max_frame_num),
            idr_pic_id: 0,
            frame_num: 0,
            next_ref_id: 0,
            next_seq: 0,
            sei_sent: false,
            rc: RateController::new(&ctx.params),
            keyframes: KeyframePlanner::new(&ctx.params),
            prev_lowres: None,
            reorder: Reorder::new(),
            weighted: None,
            last_ref_src: None,
            held_b: None,
            ctx: Arc::new(ctx),
        })
    }

    /// What every picture of the stream reads, for drivers that code pictures themselves.
    pub fn context(&self) -> &Arc<Context> {
        &self.ctx
    }

    pub fn geometry(&self) -> &Geometry {
        &self.ctx.geo
    }

    pub fn params(&self) -> &Params {
        &self.ctx.params
    }

    pub fn seq_params(&self) -> &SeqParams {
        &self.ctx.sps
    }

    /// SPS, PPS and the SEI, as they precede the first IDR picture.
    pub fn headers(&self, out: &mut NalBuffer) {
        out.push(3, NalUnitType::Sps, &self.ctx.sps.rbsp(), true);
        out.push(3, NalUnitType::Pps, &self.ctx.pps.rbsp(), false);
        out.push(0, NalUnitType::Sei, &sei::rbsp(&self.ctx.params), false);
    }

    /// The constructed picture of the last frame, after deblocking (what a decoder outputs,
    /// before cropping) if the frame is a reference or the encoder was made with
    /// `Recon::Every`; unfiltered otherwise.
    pub fn reconstruction(&self) -> &Picture {
        &self.recon
    }

    /// Reference pictures' storage this encoder holds, in use or spare. Storage is reused,
    /// never freed, so this is the most ever alive at once.
    pub fn reference_pictures(&self) -> usize {
        self.store.len() + self.spare.len()
    }

    /// Access units that underflowed the VBV because even QP 51 did not fit (0 unless the
    /// buffer is smaller than an access unit at QP 51).
    pub fn vbv_violations(&self) -> u32 {
        self.rc.vbv_violations()
    }
}
