//! The pool's only synchronisation primitives, in one place so that the loom models
//! (tests/loom_wavefront.rs, tests/loom_progress.rs) can swap them for loom's: built for a
//! model (`--cfg loom`, in a test) they are loom's atomics, locks and yield, otherwise std's.

#[cfg(all(loom, test))]
pub(crate) use loom::sync::atomic::{AtomicU32, AtomicU64, Ordering};
#[cfg(all(loom, test))]
pub(crate) use loom::sync::{Condvar, Mutex};
#[cfg(not(all(loom, test)))]
pub(crate) use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
#[cfg(not(all(loom, test)))]
pub(crate) use std::sync::{Condvar, Mutex};

/// One turn of a wait loop that has gone round `spins` times: spin briefly, then give the
/// core away (other processes may hold the core the awaited thread needs).
#[cfg(not(all(loom, test)))]
pub(crate) fn pause(spins: u32) {
    if spins < 256 {
        std::hint::spin_loop();
    } else {
        std::thread::yield_now();
    }
}

/// Under loom every wait-loop turn must yield, so that the model schedules the producer.
#[cfg(all(loom, test))]
pub(crate) fn pause(_spins: u32) {
    loom::thread::yield_now();
}

/// Turns a waiter for another picture spins before it sleeps (progress.rs). Under loom one,
/// so that the model reaches the sleep.
#[cfg(not(all(loom, test)))]
pub(crate) const SPINS_BEFORE_SLEEP: u32 = 512;
#[cfg(all(loom, test))]
pub(crate) const SPINS_BEFORE_SLEEP: u32 = 1;
