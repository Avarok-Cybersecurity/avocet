//! Who waits on whom (the `waits` feature, for the profile jobs; never in a release build):
//! every pool thread and the caller's thread keep a state, what it runs or what it waits for,
//! and a sampler thread counts the states every millisecond. The report gives, per state, the
//! mean number of threads in it, over the whole run and over the samples where fewer threads
//! ran than there are cores, and how often each wait went to sleep.
//!
//! Without the feature `enter` returns a guard of no size and nothing is counted.

/// What a thread does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[allow(dead_code)]
pub(crate) enum State {
    /// A pool thread without a job (0, in the report "off", is a thread not yet seen).
    Idle = 1,
    /// The caller's thread inside the encoder, not waiting.
    Caller,
    Analyse,
    Finish,
    CodeB,
    Look,
    /// A row of a reference (`SharedRef::wait_rows`), for the analysis of a P picture.
    RefRows,
    /// A whole reference (a B picture, a weighted copy).
    RefWhole,
    /// The finisher for its analyser's next row.
    Handoff,
    /// The caller for the oldest picture in flight.
    Collect,
    /// The caller for a frame's lookahead costs.
    Cost,
    /// A lookahead job for the half-resolution picture before it.
    LookPrev,
    /// A reader of a reference for its lock (a publish holds it).
    RefLock,
    /// A publisher for the reference's lock (readers hold it).
    PublishLock,
    /// Weighted pictures (sleeps: how many).
    Weighted,
}

#[cfg(feature = "waits")]
const STATES: usize = State::Weighted as usize + 1;
#[cfg(feature = "waits")]
const NAMES: [&str; STATES] = [
    "off",
    "idle",
    "caller",
    "analyse",
    "finish",
    "code-b",
    "look",
    "wait ref rows",
    "wait ref whole",
    "wait handoff",
    "wait collect",
    "wait cost",
    "wait look prev",
    "wait ref lock",
    "wait publish lock",
    "weighted pictures",
];

#[cfg(feature = "waits")]
mod on {
    use super::{NAMES, STATES, State};
    use std::cell::Cell;
    use std::fmt::Write;
    use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering::Relaxed};
    use std::sync::{Mutex, Once};
    use std::time::Duration;

    const SLOTS: usize = 128;
    static SLOT: [AtomicU8; SLOTS] = [const { AtomicU8::new(0) }; SLOTS];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    static SLEEPS: [AtomicU64; STATES] = [const { AtomicU64::new(0) }; STATES];
    static PARKED_NS: [AtomicU64; STATES] = [const { AtomicU64::new(0) }; STATES];
    static SAMPLER: Once = Once::new();
    /// Samples, threads in each state summed over them; the same over the underfull ones.
    static TALLY: Mutex<Tally> = Mutex::new(Tally {
        samples: 0,
        all: [0; STATES],
        under: 0,
        under_all: [0; STATES],
        running: [0; SLOTS + 1],
    });

    struct Tally {
        samples: u64,
        all: [u64; STATES],
        under: u64,
        under_all: [u64; STATES],
        /// Samples by the number of threads running.
        running: [u64; SLOTS + 1],
    }

    thread_local! {
        static MINE: Cell<Option<usize>> = const { Cell::new(None) };
    }

    fn slot() -> usize {
        MINE.with(|m| {
            m.get().unwrap_or_else(|| {
                let i = NEXT.fetch_add(1, Relaxed);
                assert!(i < SLOTS, "more threads than wait slots");
                m.set(Some(i));
                SAMPLER.call_once(|| {
                    std::thread::Builder::new()
                        .name("avocet-waits".into())
                        .spawn(sample)
                        .expect("the waits sampler");
                });
                i
            })
        })
    }

    fn running(s: u8) -> bool {
        (State::Caller as u8..=State::Look as u8).contains(&s)
    }

    fn sample() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        loop {
            std::thread::sleep(Duration::from_millis(1));
            let n = NEXT.load(Relaxed).min(SLOTS);
            let states: Vec<u8> = SLOT[..n].iter().map(|s| s.load(Relaxed)).collect();
            let run = states.iter().filter(|&&s| running(s)).count();
            let mut t = TALLY.lock().expect("waits tally");
            t.samples += 1;
            t.running[run] += 1;
            let under = run < cores;
            t.under += u64::from(under);
            for &s in &states {
                t.all[usize::from(s)] += 1;
                if under {
                    t.under_all[usize::from(s)] += 1;
                }
            }
        }
    }

    pub(crate) struct Guard(usize, u8);

    impl Drop for Guard {
        fn drop(&mut self) {
            SLOT[self.0].store(self.1, Relaxed);
        }
    }

    pub(crate) fn enter(s: State) -> Guard {
        let i = slot();
        Guard(i, SLOT[i].swap(s as u8, Relaxed))
    }

    pub(crate) fn slept(s: State) {
        SLEEPS[s as usize].fetch_add(1, Relaxed);
    }

    /// A parked task's time off the threads, waiting in state `s`.
    pub(crate) fn parked(s: State, d: Duration) {
        PARKED_NS[s as usize].fetch_add(d.as_nanos() as u64, Relaxed);
    }

    /// The table so far.
    pub fn report() -> String {
        let t = TALLY.lock().expect("waits tally");
        let (n, u) = (t.samples.max(1) as f64, t.under.max(1) as f64);
        let mut out = format!(
            "waits: {} samples of 1 ms, {:.1} % with fewer threads running than cores\n",
            t.samples,
            100.0 * t.under as f64 / n
        );
        let _ = writeln!(
            out,
            "{:<20} {:>10} {:>12} {:>10} {:>10}",
            "state", "threads", "underfull", "sleeps", "parked s"
        );
        for (k, name) in NAMES.iter().enumerate().skip(1) {
            let _ = writeln!(
                out,
                "{name:<20} {:>10.3} {:>12.3} {:>10} {:>10.3}",
                t.all[k] as f64 / n,
                t.under_all[k] as f64 / u,
                SLEEPS[k].load(Relaxed),
                PARKED_NS[k].load(Relaxed) as f64 * 1e-9
            );
        }
        let mean = t
            .running
            .iter()
            .enumerate()
            .map(|(k, &c)| k as f64 * c as f64)
            .sum::<f64>()
            / n;
        let hist: Vec<String> = t
            .running
            .iter()
            .take(17)
            .map(|&c| format!("{:.1}", 100.0 * c as f64 / n))
            .collect();
        let _ = writeln!(
            out,
            "running threads: mean {mean:.3}; % of samples by count 0..16: {}",
            hist.join(" ")
        );
        out
    }
}

#[cfg(feature = "waits")]
pub use on::report;
#[cfg(feature = "waits")]
pub(crate) use on::{enter, parked, slept};

#[cfg(not(feature = "waits"))]
pub(crate) struct Guard;

#[cfg(not(feature = "waits"))]
#[inline(always)]
pub(crate) fn enter(_: State) -> Guard {
    Guard
}

#[cfg(not(feature = "waits"))]
#[inline(always)]
pub(crate) fn slept(_: State) {}

#[cfg(not(feature = "waits"))]
#[inline(always)]
pub(crate) fn parked(_: State, _: std::time::Duration) {}

#[cfg(feature = "waits")]
const _: () = assert!(NAMES.len() == STATES);
