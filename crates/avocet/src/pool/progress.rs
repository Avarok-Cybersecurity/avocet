//! A count one thread raises and others wait for (frame threads, design 20 and 23.3 mode c):
//! how many macroblock rows of a reference picture are final. Publication is the handshake the
//! loom model checks (tests/loom_progress.rs): the producer writes the rows, then stores the
//! count with `Release`; a consumer loads it with `Acquire` before it reads them.
//!
//! A consumer never waits on its thread. It checks the count (`reached`), and if the rows are
//! not final it parks (`when`): it leaves a continuation, which the producer runs once the count
//! reaches the target. The continuation is registered under the lock the producer takes after
//! each store, so it either sees the new count or is in the list when the producer looks: none
//! is lost. A producer that fails marks the count aborted and runs every continuation, now or
//! later registered, which then finds `Aborted` instead of waiting forever.

use super::sync::{AtomicU32, Mutex, Ordering};

/// What a parked consumer leaves to be run.
pub(crate) type Then = Box<dyn FnOnce() + Send + 'static>;

/// The producer of an awaited count failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Aborted;

pub(crate) struct Progress {
    done: AtomicU32,
    aborted: AtomicU32,
    /// Parked continuations and the count each waits for.
    parked: Mutex<Vec<(u32, Then)>>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress").field("done", &self.done).finish()
    }
}

impl Progress {
    pub(crate) fn new() -> Progress {
        Progress {
            done: AtomicU32::new(0),
            aborted: AtomicU32::new(0),
            parked: Mutex::new(Vec::new()),
        }
    }

    /// Raises the count to `v`: what it counts below `v` is final.
    pub(crate) fn publish(&self, v: u32) {
        self.done.store(v, Ordering::Release);
        self.run_due();
    }

    /// Marks the producer gone: every consumer, now or later, finds `Aborted`.
    pub(crate) fn abort(&self) {
        self.aborted.store(1, Ordering::Release);
        self.run_due();
    }

    /// Runs, outside the lock, the continuations whose count is reached (all after an abort).
    fn run_due(&self) {
        let due = {
            let mut parked = self.parked.lock().expect("progress lock");
            if parked.is_empty() {
                return;
            }
            let aborted = self.aborted.load(Ordering::Acquire) != 0;
            let done = self.done.load(Ordering::Acquire);
            let (due, wait): (Vec<_>, Vec<_>) = parked.drain(..).partition(|(v, _)| aborted || *v <= done);
            *parked = wait;
            due
        };
        due.into_iter().for_each(|(_, then)| then());
    }

    /// Runs `then` once the count is at least `v` or the producer aborted: on this thread now
    /// if it is already, otherwise on the producer's thread when it is.
    pub(crate) fn when(&self, v: u32, then: Then) {
        let mut parked = self.parked.lock().expect("progress lock");
        if self.reached(v) == Ok(false) {
            parked.push((v, then));
        } else {
            drop(parked);
            then();
        }
    }

    /// Whether the count is at least `v`.
    /// The count now.
    pub(crate) fn count(&self) -> Result<u32, Aborted> {
        if self.aborted.load(Ordering::Acquire) != 0 {
            return Err(Aborted);
        }
        Ok(self.done.load(Ordering::Acquire))
    }

    pub(crate) fn reached(&self, v: u32) -> Result<bool, Aborted> {
        if self.aborted.load(Ordering::Acquire) != 0 {
            return Err(Aborted);
        }
        Ok(self.done.load(Ordering::Acquire) >= v)
    }
}
