//! The loom model of the frame threads' row handshake (design 20): `src/pool/progress.rs`
//! compiled against loom's atomics, mutex and condition variable through `src/pool/sync.rs`.
//!
//! A producer writes the rows of a picture one by one and publishes each count; two
//! consumers each wait for a count and read every row below it. Properties: a consumer never
//! reads a row before it is written (each row holds its own number, so a stale read is
//! zero); no execution deadlocks or loses a wake-up, including consumers that go to sleep
//! before the producer starts; and a producer that aborts wakes a sleeping consumer, which
//! returns `Aborted` rather than waiting forever.
//!
//! `RUSTFLAGS="--cfg loom" cargo test -p avocet --test loom_progress --release` (use a
//! separate `CARGO_TARGET_DIR`: the flag rebuilds every crate).
//! Negative controls: store the count with `Relaxed` in `Progress::publish` and load it with
//! `Relaxed` in `Progress::reached` (a stale row is read), or wait for one row less in
//! `Progress::reached` (a row not yet written is read).
#![cfg(loom)]

#[path = "../src/pool/progress.rs"]
#[allow(dead_code)]
mod progress;
#[path = "../src/pool/sync.rs"]
#[allow(dead_code)]
mod sync;

use loom::sync::Arc;
use loom::sync::atomic::{AtomicU32, Ordering};
use progress::{Aborted, Progress};

const ROWS: u32 = 3;

struct Picture {
    rows: Vec<AtomicU32>,
    progress: Progress,
}

fn picture() -> Arc<Picture> {
    Arc::new(Picture {
        rows: (0..ROWS).map(|_| AtomicU32::new(0)).collect(),
        progress: Progress::new(),
    })
}

/// Waits for `need` rows and checks every one of them.
fn consume(p: &Picture, need: u32) {
    p.progress.wait(need).expect("the producer finishes");
    for r in 0..need {
        assert_eq!(
            p.rows[r as usize].load(Ordering::Relaxed),
            r + 1,
            "row {r} read before it was final"
        );
    }
}

/// Every interleaving with up to three preemptions (as tests/loom_wavefront.rs bounds it).
fn model(f: impl Fn() + Sync + Send + 'static) {
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(3);
    model.check(f);
}

#[test]
fn consumers_read_only_published_rows() {
    model(|| {
        let p = picture();
        let consumers: Vec<_> = [2, ROWS]
            .into_iter()
            .map(|need| {
                let p = Arc::clone(&p);
                loom::thread::spawn(move || consume(&p, need))
            })
            .collect();
        for r in 0..ROWS {
            p.rows[r as usize].store(r + 1, Ordering::Relaxed);
            p.progress.publish(r + 1);
        }
        for c in consumers {
            c.join().expect("consumer");
        }
    });
}

#[test]
fn an_aborted_producer_wakes_its_waiters() {
    model(|| {
        let p = picture();
        let waiter = {
            let p = Arc::clone(&p);
            loom::thread::spawn(move || p.progress.wait(1))
        };
        p.progress.abort();
        assert_eq!(waiter.join().expect("waiter"), Err(Aborted));
    });
}
