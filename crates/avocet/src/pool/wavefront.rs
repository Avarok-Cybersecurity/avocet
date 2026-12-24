//! The row wavefront (design 2.6): the rows of a macroblock grid are claimed in order by
//! any number of workers, and column `c` of a row runs once the row above has published the
//! edge words of every column it reads: what those columns leave for the row below.
//!
//! Two shapes, both the top-right dependency (macroblock (x, y) after (x + 1, y - 1)):
//! analysis (6.4.11) reads columns up to `c + 1` of the row above, each final as soon as
//! it is constructed (`Shape::ANALYSIS`); deblocking (8.7) reads column `c`, final once the
//! row above has also filtered column `c + 1` (`Shape::DEBLOCK`). The lookahead's vector
//! search reads only the block above, final once it is searched (`Shape::LOOKAHEAD`).
//!
//! Publication is the handshake the loom model checks (tests/loom_wavefront.rs): the edge
//! words are stored `Relaxed`, then the row's progress counter with `Release`; a consumer
//! loads the counter with `Acquire` before it reads the words. Rows are claimed in order and
//! a row waits only for the one above, which an earlier claim holds, so the lowest unfinished
//! row can always proceed: no deadlock. A worker that panics marks the grid aborted, and
//! every waiter then panics too instead of waiting for it forever.

use super::sync::{AtomicU32, AtomicU64, Ordering, pause};

/// One row's work. `above` takes the edge words of each column of the row above, in column
/// order, before the first `mb` that reads it; `mb` processes a column; `edge` gives this
/// row's words for a column once the shape says they are final.
pub trait RowJob<const W: usize> {
    fn above(&mut self, col: usize, words: &[u64; W]);
    fn mb(&mut self, col: usize);
    fn edge(&self, col: usize) -> [u64; W];
}

/// What column `c` reads of the row above, and when a column's edge words are final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Column `c` reads the row above's columns up to `c + reach`.
    pub reach: usize,
    /// A column's edge words are final once the row has processed `lag` more columns.
    pub lag: usize,
}

impl Shape {
    pub const ANALYSIS: Shape = Shape { reach: 1, lag: 0 };
    pub const DEBLOCK: Shape = Shape { reach: 0, lag: 1 };
    pub const LOOKAHEAD: Shape = Shape { reach: 0, lag: 0 };
}

/// A grid of `rows` x `cols` jobs with `W` edge words per column.
#[derive(Debug)]
pub struct Wavefront<const W: usize> {
    shape: Shape,
    rows: usize,
    cols: usize,
    next: AtomicU32,
    aborted: AtomicU32,
    /// Per row, how many of its columns' edge words are published.
    progress: Vec<AtomicU32>,
    edges: Vec<AtomicU64>,
}

impl<const W: usize> Wavefront<W> {
    pub fn new(shape: Shape, rows: usize, cols: usize) -> Wavefront<W> {
        assert!(
            rows > 0 && cols > 0 && u32::try_from(rows.max(cols)).is_ok(),
            "grid {rows}x{cols}"
        );
        Wavefront {
            shape,
            rows,
            cols,
            next: AtomicU32::new(0),
            aborted: AtomicU32::new(0),
            progress: (0..rows).map(|_| AtomicU32::new(0)).collect(),
            edges: (0..rows * cols * W).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    /// Readies the grid for the next picture. `&mut` proves no worker runs; spawning the
    /// next workers publishes the stores to them.
    pub fn reset(&mut self) {
        self.next.store(0, Ordering::Relaxed);
        self.aborted.store(0, Ordering::Relaxed);
        for p in &self.progress {
            p.store(0, Ordering::Relaxed);
        }
    }

    /// The next unclaimed row, if any.
    pub fn claim(&self) -> Option<usize> {
        let r = self.next.fetch_add(1, Ordering::Relaxed) as usize;
        (r < self.rows).then_some(r)
    }

    /// Claims and runs rows until none is left.
    pub fn work(&self, mut row: impl FnMut(usize)) {
        let _abort_on_panic = AbortOnPanic(&self.aborted);
        while let Some(r) = self.claim() {
            row(r);
        }
    }

    /// Runs row `r` column by column, behind the row above unless `after_above` is false
    /// (a row that reads nothing of it, such as a slice's first).
    pub fn run_row(&self, r: usize, after_above: bool, job: &mut impl RowJob<W>) {
        let (cols, Shape { reach, lag }) = (self.cols, self.shape);
        let mut words = [0u64; W];
        let mut taken = 0;
        for c in 0..cols {
            if r > 0 && after_above {
                let need = (c + reach).min(cols - 1);
                self.wait(r - 1, need);
                while taken <= need {
                    self.read(r - 1, taken, &mut words);
                    job.above(taken, &words);
                    taken += 1;
                }
            }
            job.mb(c);
            if c >= lag {
                self.publish(r, c - lag, &job.edge(c - lag));
            }
        }
        for c in cols.saturating_sub(lag)..cols {
            self.publish(r, c, &job.edge(c));
        }
    }

    fn publish(&self, r: usize, c: usize, words: &[u64; W]) {
        let at = (r * self.cols + c) * W;
        for (cell, &w) in self.edges[at..at + W].iter().zip(words) {
            cell.store(w, Ordering::Relaxed);
        }
        self.progress[r].store(c as u32 + 1, Ordering::Release);
    }

    fn wait(&self, r: usize, c: usize) {
        let mut spins = 0;
        while self.progress[r].load(Ordering::Acquire) <= c as u32 {
            assert_eq!(self.aborted.load(Ordering::Relaxed), 0, "a wavefront worker panicked");
            pause(spins);
            spins += 1;
        }
    }

    fn read(&self, r: usize, c: usize, out: &mut [u64; W]) {
        let at = (r * self.cols + c) * W;
        for (o, cell) in out.iter_mut().zip(&self.edges[at..at + W]) {
            *o = cell.load(Ordering::Relaxed);
        }
    }
}

/// Marks the grid aborted when a worker unwinds out of `work`.
struct AbortOnPanic<'a>(&'a AtomicU32);

impl Drop for AbortOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(1, Ordering::Relaxed);
        }
    }
}
