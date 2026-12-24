//! Coding with B pictures: frames arrive in output order and wait until the frame that
//! follows them is coded as their anchor (a P, I or IDR picture); then the waiting frames
//! are coded as non-reference B pictures between the two anchors (spec 04 §2, x264's
//! `--b-adapt 0` pattern). Before an I or IDR picture the last waiting frame becomes a P
//! picture, since an IDR picture empties the reference buffer and B pictures need a later
//! reference. POC counts 2 per frame from the last IDR picture.

use super::core::{CoreEncoder, EncodedFrame, FrameKind};
use super::schedule::{Schedule, Sequential};
use crate::frame::Picture;
use crate::input::SourceFrame;
use crate::ratecontrol::FrameCost;
use alloc::vec::Vec;

/// A coded frame as `push` and `flush` report it, in decoding order.
#[derive(Debug)]
pub struct Output<'a> {
    pub frame: EncodedFrame,
    /// The frame's index in output (input) order, from 0.
    pub display: u64,
    pub src: &'a SourceFrame,
    /// Its constructed picture after deblocking (what a decoder outputs). The caller owns
    /// it; `recycle` lends the storage back for a later picture.
    pub recon: Picture,
}

#[derive(Debug)]
struct Waiting {
    src: SourceFrame,
    cost: FrameCost,
    display: u64,
    poc: i32,
}

/// The frames waiting for their anchor, and the output-order counters.
#[derive(Debug)]
pub struct Reorder {
    waiting: Vec<Waiting>,
    next_display: u64,
    idr_display: u64,
    /// Picture storage handed back by `recycle`.
    spare: Vec<Picture>,
}

impl Reorder {
    pub(super) fn new() -> Reorder {
        Reorder {
            waiting: Vec::new(),
            next_display: 0,
            idr_display: 0,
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
        let display = self.reorder.next_display;
        self.reorder.next_display += 1;
        if self.params.bframes == 0 {
            let frame = self.encode_frame_with(&src, sched);
            return self.report(frame, display, &src, out);
        }
        let (kind, cost, lowres) = self.plan_frame(&src, sched);
        self.keyframes.commit(kind);
        self.prev_lowres = lowres;
        if kind == FrameKind::Idr {
            self.drain(sched, out);
            self.reorder.idr_display = display;
        }
        let poc = 2 * (display - self.reorder.idr_display) as i32;
        let frame = Waiting {
            src,
            cost,
            display,
            poc,
        };
        match kind {
            FrameKind::P if self.reorder.waiting.len() < usize::from(self.params.bframes) => {
                self.reorder.waiting.push(frame);
            }
            FrameKind::P => self.anchor(frame, FrameKind::P, sched, out),
            FrameKind::I => {
                self.drain(sched, out);
                self.anchor(frame, FrameKind::I, sched, out);
            }
            FrameKind::Idr => self.anchor(frame, FrameKind::Idr, sched, out),
            FrameKind::B => unreachable!("the keyframe planner decides I, IDR or P"),
        }
    }

    /// Codes the frames still waiting: the last as a P picture, the others as B pictures.
    pub fn flush(&mut self, out: &mut impl FnMut(Output<'_>)) {
        self.flush_with(&mut Sequential, out);
    }

    /// `flush` with the pictures' parts run as `sched` runs them.
    pub fn flush_with<S: Schedule>(&mut self, sched: &mut S, out: &mut impl FnMut(Output<'_>)) {
        self.drain(sched, out);
    }

    fn drain<S: Schedule>(&mut self, sched: &mut S, out: &mut impl FnMut(Output<'_>)) {
        if let Some(last) = self.reorder.waiting.pop() {
            self.anchor(last, FrameKind::P, sched, out);
        }
    }

    /// Codes `frame` as `kind`, then the frames waiting before it as B pictures.
    fn anchor<S: Schedule>(
        &mut self,
        frame: Waiting,
        kind: FrameKind,
        sched: &mut S,
        out: &mut impl FnMut(Output<'_>),
    ) {
        let coded = self.code_frame(&frame.src, kind, &frame.cost, frame.poc, sched);
        self.report(coded, frame.display, &frame.src, out);
        for b in core::mem::take(&mut self.reorder.waiting) {
            let coded = self.code_frame(&b.src, FrameKind::B, &b.cost, b.poc, sched);
            self.report(coded, b.display, &b.src, out);
        }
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

    /// Hands the constructed picture to `out`; the next picture is constructed elsewhere
    /// (every picture writes all of its samples, so any storage of the size will do).
    fn report(&mut self, frame: EncodedFrame, display: u64, src: &SourceFrame, out: &mut impl FnMut(Output<'_>)) {
        let next = self.reorder.spare.pop().unwrap_or_else(|| Picture::new(&self.geo));
        let recon = core::mem::replace(&mut self.recon, next);
        out(Output {
            frame,
            display,
            src,
            recon,
        });
    }
}
