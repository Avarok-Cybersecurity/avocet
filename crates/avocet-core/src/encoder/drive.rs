//! The per-frame driver: the half-resolution costs, the keyframe planner's decision, the
//! AQ offsets, and the rate-control loop that codes the frame, hands the bits to the
//! controller and codes it again at a higher QP if the VBV cannot take them. Only the
//! accepted attempt becomes a reference picture.

use super::core::{CoreEncoder, EncodedFrame, FrameKind};
use super::frame::PictureSpec;
use super::schedule::{Schedule, Sequential};
use crate::analysis::aq;
use crate::input::SourceFrame;
use crate::params::Keyint;
use crate::ratecontrol::{FrameCost, FrameType, LowRes, Verdict};
use core::num::NonZeroU32;

impl CoreEncoder {
    /// Codes the next frame: an IDR picture first and every keyint frames, at a scene cut
    /// an IDR or (before min-keyint) a non-IDR I picture, otherwise a P picture.
    pub fn encode_frame(&mut self, src: &SourceFrame) -> EncodedFrame {
        self.encode_frame_with(src, &mut Sequential)
    }

    /// `encode_frame` with the picture's parts run as `sched` runs them (on threads, in the
    /// `avocet` crate); the result is the same for every schedule (decision D2).
    ///
    /// # Panics
    /// With B pictures, which delay frames: those streams are coded with `push`.
    pub fn encode_frame_with<S: Schedule>(&mut self, src: &SourceFrame, sched: &mut S) -> EncodedFrame {
        assert_eq!(self.params.bframes, 0, "a stream with B pictures is coded with push");
        let (kind, cost, lowres) = self.plan_frame(src, sched);
        let coded = self.code_frame(src, kind, &cost, 0, sched);
        self.keyframes.commit(kind);
        self.prev_lowres = lowres;
        coded
    }

    /// The costs of `src` and the kind the keyframe planner gives it (in output order).
    pub(super) fn plan_frame<S: Schedule>(
        &mut self,
        src: &SourceFrame,
        sched: &mut S,
    ) -> (FrameKind, FrameCost, Option<LowRes>) {
        // Under CQP without a VBV and without scene cuts nothing reads the costs.
        let reads = self.rc.reads_costs() || self.keyframes.detects_cuts();
        let lowres = reads.then(|| LowRes::new(&src.picture().y));
        let cost = lowres.as_ref().map_or(FrameCost::UNREAD, |l| self.cost_of(l, sched));
        (self.keyframes.decide(&cost), cost, lowres)
    }

    /// Codes `src` as a `kind` picture with PicOrderCnt `poc`: the AQ offsets, the
    /// rate-control loop, and the reference buffer update.
    pub(super) fn code_frame<S: Schedule>(
        &mut self,
        src: &SourceFrame,
        kind: FrameKind,
        cost: &FrameCost,
        poc: i32,
        sched: &mut S,
    ) -> EncodedFrame {
        let ty = match kind {
            FrameKind::Idr | FrameKind::I => FrameType::I,
            FrameKind::P => FrameType::P,
            FrameKind::B => FrameType::B,
        };
        let offsets = self
            .rc
            .aq_strength_x100()
            .map(|s| aq::offsets(&src.picture().y, &self.geo, s));
        let mut qp = self.rc.plan(ty, cost);
        let (nals, summary) = loop {
            let spec = PictureSpec {
                kind,
                qp,
                offsets: offsets.as_deref(),
                poc,
            };
            let (nals, summary) = self.code_picture(src, &spec, sched);
            match self.rc.commit(ty, cost, qp, 8 * nals.bytes().len() as u64) {
                Verdict::Accept => break (nals, summary),
                Verdict::Retry { qp: again } => qp = again,
            }
        };
        self.accept(kind, poc, sched);
        EncodedFrame {
            nals,
            kind,
            qp,
            summary,
        }
    }

    /// The costs of the frame; the inter cost only when P frames or scene cuts can follow
    /// (every frame of a keyint-1 stream is an IDR picture).
    fn cost_of<S: Schedule>(&self, lowres: &LowRes, sched: &mut S) -> FrameCost {
        let all_idr = self.params.keyint == Keyint::Frames(NonZeroU32::MIN);
        sched.frame_cost(
            lowres,
            self.prev_lowres.as_ref().filter(|_| !all_idr),
            &self.analysis.kernels,
        )
    }
}
