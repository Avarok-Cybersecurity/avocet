//! A picture's row chain as a task of the pool (design 23.3 mode c): it codes rows while the
//! reference rows they read are final, and otherwise parks, holding no thread, until its
//! references are a few rows further on (`SLACK_ROWS`), then is queued again in coding order.

use super::code::{Coded, Lists, Storage};
use super::rows::{self, Chain};
use super::shared::{Publisher, SharedRef};
use crate::pool::sync::pause;
use crate::pool::workers::Spawner;
use avocet_core::analysis::weights::weighted_copy;
use avocet_core::encoder::{Context, FrameTask};
use avocet_core::frame::RefPicture;
use avocet_core::inter::ref_rows_needed;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

/// How many rows past the ones it needs a parked picture waits for, so that it codes a few
/// rows per wake-up instead of one.
const SLACK_ROWS: usize = 2;
/// Turns a picture checks its reference before it parks.
const SPINS_BEFORE_PARK: u32 = 256;

pub(crate) struct PictureTask {
    pub ctx: Arc<Context>,
    pub task: FrameTask,
    pub qp: u8,
    pub lists: Lists,
    pub publisher: Option<Publisher>,
    pub storage: Option<Storage>,
    pub done: SyncSender<Coded>,
    pub spawner: Spawner,
    /// Set when the task first runs.
    started: Option<Started>,
    parked: Option<(std::time::Instant, crate::waits::State)>,
}

struct Started {
    offsets: Option<Vec<i8>>,
    weighted: Option<RefPicture>,
    chain: Chain,
    /// The next row to code and the rows published so far.
    row: usize,
    published: usize,
}

/// What stops a task: the rows of a reference it waits for, or the end of the picture.
enum Stop {
    Wait(Arc<SharedRef>, usize),
    Done,
}

impl PictureTask {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        ctx: Arc<Context>,
        task: FrameTask,
        qp: u8,
        lists: Lists,
        publisher: Option<Publisher>,
        storage: Storage,
        done: SyncSender<Coded>,
        spawner: Spawner,
    ) -> Box<PictureTask> {
        Box::new(PictureTask {
            ctx,
            task,
            qp,
            lists,
            publisher,
            storage: Some(storage),
            done,
            spawner,
            started: None,
            parked: None,
        })
    }

    /// Queues the task in coding order.
    pub(crate) fn queue(self: Box<Self>) {
        let (seq, spawner) = (self.task.seq, self.spawner.clone());
        spawner.ready(seq, move || self.run());
    }

    /// Codes rows until a reference holds the next one back (then parks) or the picture is
    /// done (then sends it).
    fn run(mut self: Box<Self>) {
        let _s = crate::waits::enter(crate::waits::State::Analyse);
        if let Some((t, s)) = self.parked.take() {
            crate::waits::parked(s, t.elapsed());
        }
        match self.rows() {
            Stop::Wait(reference, need) => {
                let s = if self.started.is_none() {
                    crate::waits::State::RefWhole
                } else {
                    crate::waits::State::RefRows
                };
                crate::waits::slept(s);
                self.parked = Some((std::time::Instant::now(), s));
                let target = (need + slack()).min(reference.rows());
                let then = Box::new(move || self.queue());
                reference.when_rows(target, then);
            }
            Stop::Done => self.finish(),
        }
    }

    fn rows(&mut self) -> Stop {
        let PictureTask {
            ctx,
            task,
            qp,
            lists,
            publisher,
            storage,
            started,
            ..
        } = self;
        if started.is_none() {
            // A weighted picture's search reads RefPicList0[0] weighted: the copy waits for
            // the whole reference.
            let mut weighted = None;
            if !task.weights.is_none() {
                let first = &lists.0[0];
                if !ready(first, first.rows()) {
                    return Stop::Wait(Arc::clone(first), first.rows());
                }
                crate::waits::slept(crate::waits::State::Weighted);
                weighted_copy(&first.read(), &task.weights, &mut weighted);
            }
            let offsets = ctx.aq_offsets(&task.src);
            let job = ctx.job(task, *qp, offsets.as_deref(), &[], &[], weighted.as_ref());
            let chain = Chain::new(&job);
            *started = Some(Started {
                offsets,
                weighted,
                chain,
                row: 0,
                published: 0,
            });
        }
        let s = started.as_mut().expect("started");
        let job = ctx.job(task, *qp, s.offsets.as_deref(), &[], &[], s.weighted.as_ref());
        let (filters, rows) = (job.filters(), job.geometry().mb_height());
        while s.row < rows {
            let need = ref_rows_needed(s.row, rows);
            if let Some(r) = lists.0.iter().chain(&lists.1).find(|r| !ready(r, need)) {
                return Stop::Wait(Arc::clone(r), need);
            }
            let st = storage.as_mut().expect("storage");
            let out = (&mut st.recon, &mut st.records[..]);
            rows::row(
                &job,
                &mut s.chain,
                s.row,
                lists,
                out,
                &filters,
                publisher.as_mut(),
                &mut s.published,
            );
            s.row += 1;
        }
        Stop::Done
    }

    /// Sends the access unit, the reference published whole.
    fn finish(mut self: Box<Self>) {
        let s = self.started.take().expect("started");
        let storage = self.storage.take().expect("storage");
        if let Some(p) = self.publisher.take() {
            p.finish(&storage.recon, &storage.records);
        }
        let (nals, summary) = self.ctx.assemble(&self.task, s.chain.finish(), &storage.records);
        let _ = self.done.send(Coded { nals, summary, storage });
    }
}

/// Whether `reference` has `rows` rows final, spinning briefly before it says no.
fn ready(reference: &SharedRef, rows: usize) -> bool {
    for spins in 0..SPINS_BEFORE_PARK {
        if reference.has_rows(rows) {
            return true;
        }
        pause(spins);
    }
    false
}

fn slack() -> usize {
    std::env::var("AVOCET_SLACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(SLACK_ROWS)
}
