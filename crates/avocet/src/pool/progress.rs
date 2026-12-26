//! A count one thread raises and others wait for (frame threads, design 20): how many
//! macroblock rows of a reference picture are final. Publication is the handshake the loom
//! model checks (tests/loom_progress.rs): the producer writes the rows, then stores the count
//! with `Release`; a consumer loads it with `Acquire` before it reads them.
//!
//! A waiter spins briefly, then sleeps on a condition variable: pictures may wait for each
//! other for up to a frame's time, too long to spin. A sleeper checks the count while it
//! holds the lock, and the producer takes the lock after each store before it wakes the
//! sleepers, so a sleeper either sees the new count or is already waiting when the wake-up
//! comes: none is lost. (A row is published a few dozen times a picture, so the lock costs
//! nothing that matters.) A producer that fails marks the count aborted, and every waiter
//! then returns `Aborted` instead of waiting forever.

use super::sync::{AtomicU32, Condvar, Mutex, Ordering, SPINS_BEFORE_SLEEP, pause};

/// The producer of an awaited count failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Aborted;

#[derive(Debug)]
pub(crate) struct Progress {
    done: AtomicU32,
    aborted: AtomicU32,
    /// The threads asleep on `wake`.
    sleepers: Mutex<u32>,
    wake: Condvar,
}

impl Progress {
    pub(crate) fn new() -> Progress {
        Progress {
            done: AtomicU32::new(0),
            aborted: AtomicU32::new(0),
            sleepers: Mutex::new(0),
            wake: Condvar::new(),
        }
    }

    /// Raises the count to `v`: what it counts below `v` is final.
    pub(crate) fn publish(&self, v: u32) {
        self.done.store(v, Ordering::Release);
        self.wake_sleepers();
    }

    /// Marks the producer gone: every waiter, now or later, returns `Aborted`.
    pub(crate) fn abort(&self) {
        self.aborted.store(1, Ordering::Release);
        self.wake_sleepers();
    }

    fn wake_sleepers(&self) {
        if *self.sleepers.lock().expect("progress lock") > 0 {
            self.wake.notify_all();
        }
    }

    /// Whether the count is at least `v`.
    fn reached(&self, v: u32) -> Result<bool, Aborted> {
        if self.aborted.load(Ordering::Acquire) != 0 {
            return Err(Aborted);
        }
        Ok(self.done.load(Ordering::Acquire) >= v)
    }

    /// Returns once the count is at least `v`, or the producer aborted.
    pub(crate) fn wait(&self, v: u32) -> Result<(), Aborted> {
        for spins in 0..SPINS_BEFORE_SLEEP {
            if self.reached(v)? {
                return Ok(());
            }
            pause(spins);
        }
        crate::waits::slept(crate::waits::State::RefRows);
        let mut sleepers = self.sleepers.lock().expect("progress lock");
        *sleepers += 1;
        let reached = loop {
            match self.reached(v) {
                Ok(false) => sleepers = self.wake.wait(sleepers).expect("progress lock"),
                done => break done.map(drop),
            }
        };
        *sleepers -= 1;
        reached
    }
}
