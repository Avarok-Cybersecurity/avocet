//! The thread pool and job scheduler (design 2.6, decision D6). `Pool` is a core
//! `Schedule`: it runs a picture's parts (`avocet_core::encoder::job`) on threads and
//! produces exactly what `Sequential` produces (decision D2), because every part is the
//! core's own pure function and the pool only chooses where and when it runs:
//!
//! 1. analysis: a row wavefront (analyse.rs), each row one macroblock behind the row above,
//!    slices side by side;
//! 2. deblocking, a second row wavefront over strips of one macroblock row each
//!    (deblock.rs), or with the loop filter off a plain row copy (copy.rs); the slices'
//!    entropy coding runs behind the analysis, row by row as rows are analysed, and what
//!    is left of it beside this phase (entropy.rs);
//! 3. the new reference's half-sample planes, in bands of rows (halfpel.rs);
//!
//! and before them the lookahead costs, a row wavefront of half-resolution blocks
//! (lookahead.rs).
//!
//! Threads hand each other data through the wavefront (wavefront.rs), written against the
//! `sync` facade the loom model swaps out, and through mutexes, whose ordering is the
//! standard library's. Each phase is one `std::thread::scope` (the workers borrow the frame's
//! data; nothing is `unsafe`); the record (docs/design/15-wp7-record.md) has their cost per
//! frame.

mod analyse;
mod copy;
mod deblock;
mod entropy;
mod halfpel;
mod lookahead;
pub(crate) mod progress;
pub(crate) mod sync;
#[cfg(test)]
mod tests;
pub(crate) mod wavefront;
pub(crate) mod workers;

use avocet_core::analysis::MbRecord;
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, split_slices};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::kernels::Kernels;
use avocet_core::ratecontrol::{FrameCost, LowRes};

#[derive(Debug)]
pub(crate) struct Pool {
    threads: usize,
    analyser: Option<analyse::Analyser>,
    deblocker: Option<deblock::Deblocker>,
    handover: Option<entropy::Handover>,
    lookahead: lookahead::Lookahead,
}

impl Pool {
    pub(crate) fn new(threads: usize) -> Pool {
        assert!(threads > 1, "one thread is the sequential schedule");
        Pool {
            threads,
            analyser: None,
            deblocker: None,
            handover: None,
            lookahead: lookahead::Lookahead::new(),
        }
    }
}

impl Schedule for Pool {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, records: &mut [MbRecord]) -> Vec<CodedSlice> {
        let geo = job.geometry();
        let analyser = self.analyser.get_or_insert_with(|| analyse::Analyser::new(geo));
        let handover = self
            .handover
            .get_or_insert_with(|| entropy::Handover::new(geo.mb_height()));
        let codings = entropy::Codings::new(job, handover);
        let owner = analyser.run(job, records, &codings, self.threads);
        for part in split_slices(job.slices(), records) {
            job.settle_after(part, None);
        }
        let sources: Vec<&Picture> = owner.iter().map(|&k| &analyser.pictures()[k]).collect();
        let records = &*records;
        let entropy = || codings.finish(job);
        let done = if job.deblocks() {
            let deblocker = self.deblocker.get_or_insert_with(|| deblock::Deblocker::new(geo));
            deblocker.run(job, &sources, records, recon, self.threads, entropy)
        } else {
            copy::run(&sources, recon, self.threads, entropy)
        };
        let mut coded: Vec<(usize, CodedSlice)> = done.into_iter().flatten().collect();
        coded.sort_by_key(|(si, _)| *si);
        coded.into_iter().map(|(_, c)| c).collect()
    }

    /// Bands on threads, each with its own intermediate row; `_scratch` is not used.
    fn half_planes(&mut self, r: &mut RefPicture, _scratch: &mut Vec<i16>, k: &Kernels) {
        halfpel::run(r, self.threads, k);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        self.lookahead.run(cur, prev, self.threads, k)
    }
}

/// Runs `f(i)` for i in 0..n, `f(0)` on the calling thread and the others on scoped
/// threads, and returns the results in order. A panic in any of them is re-raised here.
fn on_threads<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let f = &f;
        let others: Vec<_> = (1..n).map(|i| s.spawn(move || f(i))).collect();
        let mut out = Vec::with_capacity(n);
        out.push(f(0));
        for h in others {
            out.push(h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        }
        out
    })
}
