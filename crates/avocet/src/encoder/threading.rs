//! Where the encoder's pictures are coded: on the caller's thread, on frame threads
//! (`Frames`), or with a picture's parts on threads (`Pool`). With the `trace` feature the
//! one-thread driver is the traced schedule (`crate::trace`), which codes the same stream.

use crate::ext::Threads;
use crate::frames::Frames;
use crate::pool::Pool;
use avocet_core::encoder::{CoreEncoder, Output};
use avocet_core::input::SourceFrame;

#[derive(Debug)]
pub(super) enum Threading {
    #[cfg_attr(all(feature = "trace", unix), allow(dead_code))]
    One,
    #[cfg(all(feature = "trace", unix))]
    Traced(crate::trace::Traced),
    Frames(Frames),
    Pool(Pool),
}

impl Threading {
    /// Frame threads, unless pictures go one at a time: with a VBV, where each waits for the
    /// one before (rate-control lag 0), and with zerolatency, where `encode` returns its own
    /// frame (frame threads would hold frames back, as x264's do; zerolatency turns them
    /// off there too). Then the threads work inside each picture.
    pub(super) fn of(core: &CoreEncoder, threads: Threads, zero_latency: bool) -> Threading {
        match (thread_count(threads), core.rate_lag(), zero_latency) {
            (1, _, _) => Threading::one(),
            (n, Some(0), _) | (n, _, true) => Threading::Pool(Pool::new(n)),
            (n, _, false) => Threading::Frames(Frames::new(core, n)),
        }
    }

    #[cfg(not(all(feature = "trace", unix)))]
    fn one() -> Threading {
        Threading::One
    }

    #[cfg(all(feature = "trace", unix))]
    fn one() -> Threading {
        Threading::Traced(crate::trace::Traced::default())
    }

    pub(super) fn push(&mut self, core: &mut CoreEncoder, src: SourceFrame, take: &mut impl FnMut(Output<'_>)) {
        match self {
            Threading::One => core.push(src, take),
            #[cfg(all(feature = "trace", unix))]
            Threading::Traced(t) => core.push_with(src, t, take),
            Threading::Frames(f) => f.push(core, src, take),
            Threading::Pool(pool) => core.push_with(src, pool, take),
        }
    }

    pub(super) fn flush(&mut self, core: &mut CoreEncoder, take: &mut impl FnMut(Output<'_>)) {
        match self {
            Threading::One => core.flush(take),
            #[cfg(all(feature = "trace", unix))]
            Threading::Traced(t) => core.flush_with(t, take),
            Threading::Frames(f) => f.flush(core, take),
            Threading::Pool(pool) => core.flush_with(pool, take),
        }
    }

    /// The row trace so far (`Encoder::row_trace`): empty unless the one-thread driver runs.
    #[cfg(all(feature = "trace", unix))]
    pub(super) fn row_trace(&self) -> &[crate::trace::RowSample] {
        match self {
            Threading::Traced(t) => t.samples(),
            _ => &[],
        }
    }
}

/// `Threads::count` on this machine (1 hardware thread if it cannot tell).
fn thread_count(threads: Threads) -> usize {
    threads.count(std::thread::available_parallelism().map_or(1, |n| n.get()))
}
