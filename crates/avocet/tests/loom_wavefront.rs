//! The loom model of the row wavefront's handshake (proof plan 4.2, design 2.6):
//! `src/pool/wavefront.rs` compiled against loom's atomics through `src/pool/sync.rs`.
//!
//! Two workers and the frame thread over a 3-row, 3-column job grid, in every shape
//! (analysis, deblocking, lookahead). Properties: no column is processed before the columns
//! of the row above its shape waits for have been processed (above-right for analysis and
//! deblocking, above for the lookahead), and what it reads from the row above is the
//! published value;
//! every row is acknowledged exactly once; the frame thread's join returns only after every
//! acknowledgement; and no execution deadlocks, including a worker that finds the queue empty.
//!
//! `RUSTFLAGS="--cfg loom" cargo test -p avocet --test loom_wavefront --release` (use a
//! separate `CARGO_TARGET_DIR`: the flag rebuilds every crate).
//! Negative control (chapter 4.5): store the progress counter with `Relaxed` in
//! `Wavefront::publish` and loom must find an execution that reads a stale value.
#![cfg(loom)]

#[path = "../src/pool/sync.rs"]
#[allow(dead_code)]
mod sync;
#[path = "../src/pool/wavefront.rs"]
#[allow(dead_code)]
mod wavefront;

use loom::sync::Arc;
use loom::sync::atomic::{AtomicU64, Ordering};
use wavefront::{RowJob, Shape, Wavefront};

const ROWS: usize = 3;
const COLS: usize = 3;

/// The value of (row, col): its own number plus 10 times the value it read from the
/// column above, so a stale read changes every value below it.
fn value(row: usize, col: usize, above: u64) -> u64 {
    10 * above + (row * COLS + col + 1) as u64
}

fn expected() -> [[u64; COLS]; ROWS] {
    let mut v = [[0; COLS]; ROWS];
    for r in 0..ROWS {
        for c in 0..COLS {
            v[r][c] = value(r, c, if r == 0 { 0 } else { v[r - 1][c] });
        }
    }
    v
}

struct Grid {
    wf: Wavefront<1>,
    wf_shape: Shape,
    values: Vec<AtomicU64>,
    acks: Vec<AtomicU64>,
}

/// One row of the grid as the wavefront runs it.
struct Row<'g> {
    g: &'g Grid,
    r: usize,
    above: [u64; COLS],
    values: [u64; COLS],
}

impl RowJob<1> for Row<'_> {
    fn above(&mut self, c: usize, words: &[u64; 1]) {
        self.above[c] = words[0];
    }

    fn mb(&mut self, c: usize) {
        let r = self.r;
        // The last column of the row above that the shape makes this one wait for must be
        // done before it starts: its value is already recorded.
        let Shape { reach, lag } = self.g.wf_shape;
        let need = c + reach + lag;
        if r > 0 && need < COLS {
            let done = self.g.values[(r - 1) * COLS + need].load(Ordering::Relaxed);
            assert_ne!(done, 0, "({r}, {c}) ran before ({}, {need}) was done", r - 1);
        }
        self.values[c] = value(r, c, if r == 0 { 0 } else { self.above[c] });
        self.g.values[r * COLS + c].store(self.values[c], Ordering::Relaxed);
    }

    fn edge(&self, c: usize) -> [u64; 1] {
        [self.values[c]]
    }
}

fn worker(g: &Grid) {
    g.wf.work(|r| {
        let mut row = Row {
            g,
            r,
            above: [0; COLS],
            values: [0; COLS],
        };
        g.wf.run_row(r, true, &mut row);
        g.acks[r].fetch_add(1, Ordering::Relaxed);
    });
}

/// Every interleaving with up to three preemptions (loom's bound for models of this size:
/// seconds; unbounded, hours) of two workers over the grid, joined by the frame thread.
fn model(shape: Shape) {
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(3);
    model.check(move || {
        let g = Arc::new(Grid {
            wf: Wavefront::new(shape, ROWS, COLS),
            wf_shape: shape,
            values: (0..ROWS * COLS).map(|_| AtomicU64::new(0)).collect(),
            acks: (0..ROWS).map(|_| AtomicU64::new(0)).collect(),
        });
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let g = Arc::clone(&g);
                loom::thread::spawn(move || worker(&g))
            })
            .collect();
        for w in workers {
            w.join().expect("worker");
        }
        let want = expected();
        for r in 0..ROWS {
            assert_eq!(g.acks[r].load(Ordering::Relaxed), 1, "row {r} acknowledged once");
            for c in 0..COLS {
                assert_eq!(g.values[r * COLS + c].load(Ordering::Relaxed), want[r][c], "({r}, {c})");
            }
        }
        assert!(g.wf.claim().is_none(), "the queue stays empty");
    });
}

#[test]
fn analysis_shape() {
    model(Shape::ANALYSIS);
}

#[test]
fn deblock_shape() {
    model(Shape::DEBLOCK);
}

#[test]
fn lookahead_shape() {
    model(Shape::LOOKAHEAD);
}
