//! Coding with B pictures: frames arrive in output order and wait until the frame that
//! follows them is coded as their anchor (a P, I or IDR picture); then the waiting frames
//! are coded as non-reference B pictures between the two anchors (spec 04 §2, x264's
//! `--b-adapt 0` pattern). Before an I or IDR picture the last waiting frame becomes a P
//! picture, since an IDR picture empties the reference buffer and B pictures need a later
//! reference. POC counts 2 per frame from the last IDR picture.

use super::core::{CoreEncoder, EncodedFrame, FrameKind};
use super::minigop::Sight;
use super::schedule::{Schedule, Sequential};
use super::task::FrameTask;
use crate::analysis::scroll::RowHashes;
use crate::frame::Picture;
use crate::input::SourceFrame;
use crate::inter::Mv;
use crate::ratecontrol::FrameCost;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// A coded frame as `push` and `flush` report it, in decoding order.
#[derive(Debug)]
pub struct Output<'a> {
    pub frame: EncodedFrame,
    /// The frame's index in output (input) order, from 0.
    pub display: u64,
    pub src: &'a SourceFrame,
    /// Its constructed picture after deblocking (what a decoder outputs), except for a
    /// picture no other predicts from under `Recon::References`, which is left unfiltered.
    /// The caller owns it; `recycle` lends the storage back for a later picture.
    pub recon: Picture,
}

#[derive(Debug)]
pub(super) struct Waiting {
    src: Arc<SourceFrame>,
    cost: FrameCost,
    display: u64,
    poc: i32,
    scroll: i32,
    /// The lookahead's vectors from the anchors before and after it.
    pub(super) near: [Vec<Mv>; 2],
}

/// The frames waiting for their anchor, and the output-order counters.
#[derive(Debug)]
pub struct Reorder {
    pub(super) waiting: Vec<Waiting>,
    /// The last anchor and the waiting frames as the choice by content sees them (`adapt_b`).
    pub(super) sight: Sight,
    pub(super) next_display: u64,
    idr_display: u64,
    /// The rows of the last frame admitted, where the stream searches for scrolls, and how far
    /// it had scrolled since the stream began.
    pub(super) rows: Option<RowHashes>,
    scroll: i32,
    /// Picture storage handed back by `recycle`.
    spare: Vec<Picture>,
}

impl Reorder {
    pub(super) fn new() -> Reorder {
        Reorder {
            waiting: Vec::new(),
            sight: Sight::default(),
            next_display: 0,
            idr_display: 0,
            rows: None,
            scroll: 0,
            spare: Vec::new(),
        }
    }
}

impl CoreEncoder {
    /// Takes the next frame in output order and reports the frames that can be coded now,
    /// in decoding order (none while it waits for an anchor; without B pictures, itself).
    pub fn push(&mut self, src: SourceFrame, out: &mut impl FnMut(Output<'_>)) {
        self.push_with(src, &mut Sequential, out);
    }

    /// `push` with the pictures' parts run as `sched` runs them.
    pub fn push_with<S: Schedule>(&mut self, src: SourceFrame, sched: &mut S, out: &mut impl FnMut(Output<'_>)) {
        let src = Arc::new(src);
        let cost = self.lookahead(&src, sched);
        let mut tasks = Vec::new();
        self.admit(src, cost, &mut tasks);
        self.run_all(tasks, sched, out);
    }

    /// Codes the frames still waiting: the last as a P picture, the others as B pictures.
    pub fn flush(&mut self, out: &mut impl FnMut(Output<'_>)) {
        self.flush_with(&mut Sequential, out);
    }

    /// `flush` with the pictures' parts run as `sched` runs them.
    pub fn flush_with<S: Schedule>(&mut self, sched: &mut S, out: &mut impl FnMut(Output<'_>)) {
        let mut tasks = Vec::new();
        self.drain(&mut tasks);
        self.run_all(tasks, sched, out);
    }

    /// Takes the next frame in output order with its lookahead costs (`FrameCost::UNREAD`
    /// unless `reads_costs`), decides its kind and appends the tasks that can be planned now
    /// to `tasks`, in coding order. Drivers that code tasks themselves call this and `drain`
    /// instead of `push` and `flush`; they must code every task and commit it in order.
    pub fn admit(&mut self, src: Arc<SourceFrame>, cost: FrameCost, tasks: &mut Vec<FrameTask>) {
        let display = self.reorder.next_display;
        self.reorder.next_display += 1;
        let distance = self.scrolled(&src);
        // A scrolled picture is the one before it, moved: no scene cut, whatever the lookahead
        // (whose search does not reach that far) makes of it.
        let seen = match distance {
            0 => cost,
            _ => FrameCost {
                histogram_change: cost.histogram_change.map(|_| 0),
                ..cost
            },
        };
        let kind = self.keyframes.decide(&seen);
        self.keyframes.commit(kind);
        self.reorder.scroll = self.reorder.scroll.saturating_add(distance);
        let scroll = self.reorder.scroll;
        if self.ctx.params.bframes == 0 {
            tasks.push(self.plan_task(src, (display, 0), scroll, cost, kind, [Vec::new(), Vec::new()]));
            return;
        }
        if matches!(kind, FrameKind::Idr | FrameKind::I) {
            self.drain(tasks);
        }
        if self.ctx.params.adapt_b {
            let low = self.ctx.lowres(&src);
            self.reorder.sight.push(low, distance != 0, self.ctx.kernels());
        }
        if kind == FrameKind::Idr {
            self.reorder.idr_display = display;
        }
        let poc = 2 * (display - self.reorder.idr_display) as i32;
        let frame = Waiting {
            src,
            cost,
            display,
            poc,
            scroll,
            near: [Vec::new(), Vec::new()],
        };
        match kind {
            FrameKind::P => {
                self.reorder.waiting.push(frame);
                if self.reorder.waiting.len() > usize::from(self.ctx.params.bframes) {
                    self.close_one(tasks);
                }
            }
            FrameKind::I | FrameKind::Idr => {
                // It is the only frame in sight but for the anchor before it.
                self.reorder.sight.restart();
                self.anchor(frame, kind, tasks);
            }
            FrameKind::B => unreachable!("the keyframe planner decides I, IDR or P"),
        }
    }

    /// Appends the tasks of the frames still waiting, the last as a P picture.
    pub fn drain(&mut self, tasks: &mut Vec<FrameTask>) {
        while !self.reorder.waiting.is_empty() {
            self.close_one(tasks);
        }
    }

    /// Plans `frame` as `kind`, then the frames waiting before it as B pictures.
    pub(super) fn anchor(&mut self, frame: Waiting, kind: FrameKind, tasks: &mut Vec<FrameTask>) {
        tasks.push(self.plan_task(
            frame.src,
            (frame.display, frame.poc),
            frame.scroll,
            frame.cost,
            kind,
            frame.near,
        ));
        for b in core::mem::take(&mut self.reorder.waiting) {
            tasks.push(self.plan_task(b.src, (b.display, b.poc), b.scroll, b.cost, FrameKind::B, b.near));
        }
    }

    /// Codes `tasks` in order. Before each, the store keeps only the references planning
    /// still holds or a task still to run lists (`prune`), so a reference retired by this
    /// batch's planning lends its storage to the references the batch constructs.
    fn run_all<S: Schedule>(&mut self, tasks: Vec<FrameTask>, sched: &mut S, out: &mut impl FnMut(Output<'_>)) {
        for (i, task) in tasks.iter().enumerate() {
            self.prune(&tasks[i..]);
            let frame = self.run(task, sched);
            self.report(frame, task.display, &task.src, out);
        }
        self.prune(&[]);
        tasks.into_iter().for_each(|t| self.recycle_source(t.src));
    }

    /// Takes back a coded task's source frame: its storage serves a later frame
    /// (`source_storage`) once nothing else holds it (planning keeps the last reference's
    /// source for the next weights, a driver may keep it in flight).
    pub fn recycle_source(&mut self, src: Arc<SourceFrame>) {
        if let Ok(src) = Arc::try_unwrap(src) {
            self.sources.push(src.into_picture());
        }
    }

    /// Storage for the caller's next source frame (`SourceFrame::convert_into`): a recycled
    /// source's, or new.
    pub fn source_storage(&mut self) -> Picture {
        self.sources.pop().unwrap_or_else(|| Picture::new(&self.ctx.geo))
    }

    /// Lends a picture an `Output` carried back to the encoder, whose next pictures are
    /// constructed in it instead of in new storage.
    pub fn recycle(&mut self, pic: Picture) {
        assert_eq!(
            (pic.y.width(), pic.y.height()),
            (self.recon.y.width(), self.recon.y.height())
        );
        self.reorder.spare.push(pic);
    }

    /// A picture's storage for a driver that constructs pictures itself: one handed back by
    /// `recycle`, or new.
    pub fn picture(&mut self) -> Picture {
        self.reorder.spare.pop().unwrap_or_else(|| Picture::new(&self.ctx.geo))
    }

    /// Hands the constructed picture to `out`; the next picture is constructed elsewhere
    /// (every picture writes all of its samples, so any storage of the size will do).
    fn report(&mut self, frame: EncodedFrame, display: u64, src: &SourceFrame, out: &mut impl FnMut(Output<'_>)) {
        let next = self.picture();
        let recon = core::mem::replace(&mut self.recon, next);
        out(Output {
            frame,
            display,
            src,
            recon,
        });
    }
}
