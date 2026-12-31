//! The sequential driver: the lookahead costs of each frame, then each planned task in coding
//! order through the rate-control loop (code the picture, hand the bits to the controller,
//! code it again at a higher QP if the VBV cannot take them), and the accepted picture into
//! the store of references. Drivers that code several pictures at once (the `avocet`
//! crate's frame threads) run the same steps: the same tasks, planned and committed in the
//! same order, so the stream is the same (decision D2, design 20).

use super::core::{CoreEncoder, EncodedFrame};
use super::reading::Reading;
use super::schedule::{Schedule, Sequential};
use super::task::FrameTask;
use crate::analysis::MbRecord;
use crate::frame::{RefMeta, RefPicture};
use crate::input::SourceFrame;
use crate::ratecontrol::{FrameCost, LowRes, Verdict};
use alloc::sync::Arc;
use alloc::vec::Vec;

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
        assert_eq!(
            self.ctx.params.bframes, 0,
            "a stream with B pictures is coded with push"
        );
        let src = Arc::new(src.clone());
        let reading = self.lookahead(&src, sched);
        let mut tasks = Vec::new();
        self.admit_read(src, reading, &mut Sequential, &mut tasks);
        let task = tasks.pop().expect("without B pictures every frame is coded at once");
        let frame = self.run(&task, sched);
        self.prune(&[]);
        frame
    }

    /// Whether planning reads the frames' costs: the rate controller (all but CQP) or the
    /// keyframe planner (scene cuts). Without, `admit` takes `FrameCost::UNREAD`.
    pub fn reads_costs(&self) -> bool {
        self.rc.reads_costs() || self.keyframes.detects_cuts()
    }

    /// Whether a driver may plan `task` now: every commit its QP depends on has arrived
    /// (`RateController::can_plan`).
    pub fn may_plan(&self, task: &FrameTask) -> bool {
        self.rc.can_plan(task.seq)
    }

    /// The slice QP of `task`, the next in coding order (`RateController::plan_frame`).
    pub fn plan(&mut self, task: &FrameTask) -> u8 {
        self.rc.plan_frame(task.seq, task.frame_type(), &task.cost)
    }

    /// Hands the bits `task`, coded at `qp`, produced to the rate controller, in coding
    /// order (`RateController::commit`).
    pub fn commit(&mut self, task: &FrameTask, qp: u8, bits: u64) -> Verdict {
        self.rc.commit(task.seq, task.frame_type(), &task.cost, qp, bits)
    }

    /// The frames between a frame and the last one whose bits its QP depends on
    /// (`RateController::lag`): `Some(0)` with a VBV, which codes frames one at a time.
    pub fn rate_lag(&self) -> Option<u64> {
        self.rc.lag()
    }

    /// What planning reads of `src`, its costs after the previous frame's; its half-resolution
    /// picture is kept for the next frame's.
    pub(super) fn lookahead<S: Schedule>(&mut self, src: &SourceFrame, sched: &mut S) -> Reading {
        let lowres: Option<Arc<LowRes>> = self.reads_costs().then(|| Arc::new(self.ctx.lowres(src)));
        let cost = lowres.as_ref().map_or(FrameCost::UNREAD, |l| {
            sched.frame_cost(
                l,
                self.ctx.cost_prev(self.prev_lowres.as_deref()),
                &self.ctx.analysis.kernels,
            )
        });
        self.prev_lowres.clone_from(&lowres);
        self.ctx.reading(src, lowres, cost)
    }

    /// Codes `task` (the next in coding order): its QP from the rate controller, the
    /// rate-control loop, and the picture into the store if it becomes a reference.
    pub(super) fn run<S: Schedule>(&mut self, task: &FrameTask, sched: &mut S) -> EncodedFrame {
        let ty = task.frame_type();
        let offsets = self.ctx.qp_offsets(task);
        let mut qp = self.rc.plan_frame(task.seq, ty, &task.cost);
        let (nals, summary) = loop {
            let resolve = |list: &[RefMeta]| -> Vec<&RefPicture> {
                list.iter()
                    .map(|m| {
                        self.store
                            .iter()
                            .find(|r| r.id == m.id)
                            .expect("a listed reference is stored")
                    })
                    .collect()
            };
            let (l0, l1) = (resolve(&task.l0), resolve(&task.l1));
            let (nals, summary) = self.ctx.code(
                task,
                qp,
                offsets.as_deref(),
                (&l0, &l1),
                sched,
                &mut self.recon,
                &mut self.records,
                &mut self.weighted,
            );
            match self
                .rc
                .commit(task.seq, ty, &task.cost, qp, 8 * nals.bytes().len() as u64)
            {
                Verdict::Accept => break (nals, summary),
                Verdict::Retry { qp: again } => qp = again,
            }
        };
        if let Some(meta) = task.becomes {
            self.store_reference(meta, sched);
        }
        EncodedFrame {
            nals,
            kind: task.kind,
            qp,
            summary,
        }
    }

    /// Makes the deblocked picture the reference `meta`, constructed in spare reference
    /// storage (new storage only while there is none): its samples, then its half-sample
    /// planes as `sched` runs them, with the kept intermediate row. With B pictures it also
    /// keeps the co-located motion they read.
    fn store_reference<S: Schedule>(&mut self, meta: RefMeta, sched: &mut S) {
        let (w, h) = (self.recon.y.width(), self.recon.y.height());
        let mut pic = self.spare.pop().unwrap_or_else(|| RefPicture::blank(w, h));
        pic.refill_samples(&self.recon, meta.frame_num, meta.id);
        sched.half_planes(&mut pic, &mut self.half_scratch, &self.ctx.analysis.kernels);
        pic.poc = meta.poc;
        if self.ctx.params.bframes > 0 {
            pic.col.clear();
            pic.col.extend(self.records.iter().map(MbRecord::corners));
        }
        self.store.push(pic);
    }

    /// Moves the stored references that planning no longer holds and none of `pending` (the
    /// tasks still to run) lists to the spare storage.
    pub(super) fn prune(&mut self, pending: &[FrameTask]) {
        let live: Vec<u32> = self.live_refs().collect();
        let listed = |id: u32| pending.iter().any(|t| t.l0.iter().chain(&t.l1).any(|m| m.id == id));
        let (keep, gone): (Vec<RefPicture>, Vec<RefPicture>) = core::mem::take(&mut self.store)
            .into_iter()
            .partition(|r| live.contains(&r.id) || listed(r.id));
        self.store = keep;
        self.spare.extend(gone);
    }
}
