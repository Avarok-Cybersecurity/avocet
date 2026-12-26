//! Frame threads (design 20, 23.3 mode c): several pictures in flight, each a row chain on a
//! persistent pool, a picture's macroblock row starting once the rows of its references it
//! can read are final (task.rs, rows.rs, shared.rs).
//!
//! The stream is the sequential one for every thread count (decision D2) because the
//! threads change only where and when the core's functions run, never their inputs:
//! planning (keyframes, B pictures, reference lists) runs here on the caller's thread in
//! input order, the lookahead costs are `Context::cost` of the same frames, each picture's
//! QP is planned in coding order from the commits of the frames its rate-control lag
//! allows (`RateController::lag`, fixed by the rate mode), and each picture reads only
//! reference rows that are final, so they hold what they hold in the sequential driver.
//! A stream with a VBV, whose lag is 0, is not coded here.

mod code;
mod dispatch;
mod look;
mod rows;
mod shared;
mod task;

use crate::pool::workers::Workers;
use avocet_core::encoder::{Context, CoreEncoder, EncodedFrame, FrameTask, Output};
use avocet_core::frame::RefPicture;
use avocet_core::input::SourceFrame;
use avocet_core::ratecontrol::{FrameCost, Verdict};
use code::{Coded, Storage};
use shared::SharedRef;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// A picture on a thread.
#[derive(Debug)]
struct Flying {
    task: FrameTask,
    qp: u8,
    done: Receiver<Coded>,
}

#[derive(Debug)]
pub(crate) struct Frames {
    /// One thread per thread asked for: a picture waiting for its references parks and holds
    /// none (task.rs).
    workers: Workers,
    /// Pictures in flight at most (`in_flight`).
    in_flight: usize,
    ctx: Arc<Context>,
    look: look::Chain,
    /// Frames waiting for their costs, in input order.
    looking: VecDeque<(Arc<SourceFrame>, Receiver<FrameCost>)>,
    /// Pictures planned and not yet on a thread, in coding order.
    planned: VecDeque<FrameTask>,
    flying: VecDeque<Flying>,
    /// The references of the pictures planned so far.
    refs: Vec<Arc<SharedRef>>,
    /// References no longer listed, until the last picture reading them is done.
    retired: Vec<Arc<SharedRef>>,
    spare_refs: Vec<RefPicture>,
    spare: Vec<Storage>,
}

impl Frames {
    pub(crate) fn new(core: &CoreEncoder, threads: usize) -> Frames {
        assert!(threads > 1, "one thread is the sequential driver");
        assert_ne!(core.rate_lag(), Some(0), "a VBV codes one frame at a time");
        Frames {
            workers: Workers::new(threads),
            in_flight: in_flight(threads),
            ctx: Arc::clone(core.context()),
            look: look::Chain::default(),
            looking: VecDeque::new(),
            planned: VecDeque::new(),
            flying: VecDeque::new(),
            refs: Vec::new(),
            retired: Vec::new(),
            spare_refs: Vec::new(),
            spare: Vec::new(),
        }
    }

    /// Takes the next frame in input order; reports the pictures finished meanwhile, in
    /// coding order.
    pub(crate) fn push(&mut self, core: &mut CoreEncoder, src: SourceFrame, out: &mut impl FnMut(Output<'_>)) {
        let _c = crate::waits::enter(crate::waits::State::Caller);
        let src = Arc::new(src);
        if core.reads_costs() {
            let costs = self.look.queue(&self.workers, &self.ctx, &src);
            self.looking.push_back((src, costs));
        } else {
            let mut tasks = Vec::new();
            core.admit(src, FrameCost::UNREAD, &mut tasks);
            self.planned.extend(tasks);
        }
        self.pump(core, out, false);
    }

    /// Codes every frame still waiting and reports the rest of the pictures.
    pub(crate) fn flush(&mut self, core: &mut CoreEncoder, out: &mut impl FnMut(Output<'_>)) {
        self.admit(core, true);
        let mut tasks = Vec::new();
        core.drain(&mut tasks);
        self.planned.extend(tasks);
        self.pump(core, out, true);
    }

    /// Admits the frames whose costs have arrived (all of them when `all`, or while more
    /// than `in_flight` wait).
    fn admit(&mut self, core: &mut CoreEncoder, all: bool) {
        while let Some((_, costs)) = self.looking.front() {
            let cost = if all || self.looking.len() > self.in_flight {
                let _w = crate::waits::enter(crate::waits::State::Cost);
                costs.recv().expect("a lookahead thread failed")
            } else {
                match costs.try_recv() {
                    Ok(c) => c,
                    Err(_) => break,
                }
            };
            let (src, _) = self.looking.pop_front().expect("front");
            let mut tasks = Vec::new();
            core.admit(src, cost, &mut tasks);
            self.planned.extend(tasks);
        }
    }

    /// Admits, dispatches and collects until the pictures in flight fill the threads (or,
    /// when `all`, until every picture is done).
    fn pump(&mut self, core: &mut CoreEncoder, out: &mut impl FnMut(Output<'_>), all: bool) {
        loop {
            self.admit(core, all);
            while self.flying.len() < self.in_flight && self.planned.front().is_some_and(|t| core.may_plan(t)) {
                let task = self.planned.pop_front().expect("front");
                self.dispatch(core, task);
            }
            let full = self.flying.len() >= self.in_flight || self.planned.len() > self.in_flight;
            let wait = !self.flying.is_empty() && (all || full);
            if !self.collect(core, out, wait) && !wait {
                return;
            }
            if all && self.flying.is_empty() && self.planned.is_empty() && self.looking.is_empty() {
                return;
            }
        }
    }

    /// Reports the finished pictures at the front, in coding order, waiting for the first
    /// one when `wait`; returns whether it reported any.
    fn collect(&mut self, core: &mut CoreEncoder, out: &mut impl FnMut(Output<'_>), mut wait: bool) -> bool {
        let mut any = false;
        while let Some(f) = self.flying.front() {
            let coded = if wait {
                let _w = crate::waits::enter(crate::waits::State::Collect);
                f.done.recv().expect("a frame thread failed")
            } else {
                match f.done.try_recv() {
                    Ok(c) => c,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(e) => panic!("a frame thread failed: {e}"),
                }
            };
            wait = false;
            let f = self.flying.pop_front().expect("front");
            let bits = 8 * coded.nals.bytes().len() as u64;
            assert_eq!(core.commit(&f.task, f.qp, bits), Verdict::Accept, "no VBV here");
            let Coded {
                nals,
                summary,
                mut storage,
            } = coded;
            let recon = std::mem::replace(&mut storage.recon, core.picture());
            self.spare.push(storage);
            let frame = EncodedFrame {
                nals,
                kind: f.task.kind,
                qp: f.qp,
                summary,
            };
            out(Output {
                frame,
                display: f.task.display,
                src: &f.task.src,
                recon,
            });
            core.recycle_source(f.task.src);
            any = true;
        }
        self.retire(core);
        any
    }

    /// Retires the references neither planning nor a planned picture lists any more, and
    /// takes back the storage of retired ones no picture reads.
    fn retire(&mut self, core: &CoreEncoder) {
        let live: Vec<u32> = core.live_refs().collect();
        let listed = |id: u32| {
            self.planned
                .iter()
                .any(|t| t.l0.iter().chain(&t.l1).any(|m| m.id == id))
        };
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.refs)
            .into_iter()
            .partition(|r| live.contains(&r.meta.id) || listed(r.meta.id));
        self.refs = keep;
        self.retired.extend(gone);
        let (free, busy): (Vec<_>, Vec<_>) = std::mem::take(&mut self.retired)
            .into_iter()
            .partition(|r| Arc::strong_count(r) == 1);
        self.retired = busy;
        self.spare_refs
            .extend(free.into_iter().filter_map(SharedRef::into_storage));
    }
}

/// Pictures in flight on `threads` workers: half as many again, so that the pictures parked
/// behind their references leave every worker a picture to code (thought-driver.md, rule 3).
fn in_flight(threads: usize) -> usize {
    std::env::var("AVOCET_IN_FLIGHT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(threads + threads.div_ceil(2))
}
