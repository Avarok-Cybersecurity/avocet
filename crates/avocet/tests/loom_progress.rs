//! The loom model of the frame threads' row handshake (design 20): `src/pool/progress.rs`
//! compiled against loom's atomics, mutex and condition variable through `src/pool/sync.rs`.
//!
//! A producer writes the rows of a picture one by one and publishes each count; two
//! consumers each park for a count (`Progress::when`) and, when resumed, read every row below
//! it. Properties: a consumer never reads a row before it is written (each row holds its own
//! number, so a stale read is zero); every continuation runs exactly once, including those
//! parked before the producer starts (no lost wake-up); and a producer that aborts runs a
//! parked continuation, which finds `Aborted`.
//!
//! `RUSTFLAGS="--cfg loom" cargo test -p avocet --test loom_progress --release` (use a
//! separate `CARGO_TARGET_DIR`: the flag rebuilds every crate).
//! Negative controls: store the count with `Relaxed` in `Progress::publish` and load it with
//! `Relaxed` in `Progress::reached` (a stale row is read), wait for one row less in
//! `Progress::reached` (a row not yet written is read), or check the count in `when` before
//! taking the lock (a continuation is lost).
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
    resumed: AtomicU32,
}

fn picture() -> Arc<Picture> {
    Arc::new(Picture {
        rows: (0..ROWS).map(|_| AtomicU32::new(0)).collect(),
        progress: Progress::new(),
        resumed: AtomicU32::new(0),
    })
}

/// Parks for `need` rows; the continuation checks every one of them and counts itself.
fn consume(p: &Arc<Picture>, need: u32) {
    let q = Arc::clone(p);
    p.progress.when(
        need,
        Box::new(move || {
            assert_eq!(q.progress.reached(need), Ok(true), "resumed early");
            for r in 0..need {
                assert_eq!(
                    q.rows[r as usize].load(Ordering::Relaxed),
                    r + 1,
                    "row {r} read before it was final"
                );
            }
            q.resumed.fetch_add(1, Ordering::Relaxed);
        }),
    );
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
        assert_eq!(p.resumed.load(Ordering::Relaxed), 2, "every continuation runs once");
    });
}

#[test]
fn an_aborted_producer_runs_its_parked_continuations() {
    model(|| {
        let p = picture();
        let parker = {
            let p = Arc::clone(&p);
            loom::thread::spawn(move || {
                let q = Arc::clone(&p);
                p.progress.when(
                    1,
                    Box::new(move || {
                        assert_eq!(q.progress.reached(1), Err(Aborted));
                        q.resumed.fetch_add(1, Ordering::Relaxed);
                    }),
                );
            })
        };
        p.progress.abort();
        parker.join().expect("parker");
        assert_eq!(p.resumed.load(Ordering::Relaxed), 1, "the continuation ran");
    });
}
