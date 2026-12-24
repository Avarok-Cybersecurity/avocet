//! Phase 1: analysis as a row wavefront (`Shape::ANALYSIS`): macroblock (x, y) starts once
//! (x + 1, y - 1) is constructed, the top-right neighbour of 6.4.11. Each worker analyses
//! the rows it claims into its own picture. What a row reads of the row above arrives as
//! that row publishes it: the last line of constructed samples of each column as edge
//! words, and each macroblock's decision record through a write-once cell, published before
//! the edge words that announce it. A slice's first row reads nothing above it and does
//! not wait, so slices run side by side as well.

use super::entropy::Codings;
use super::on_threads;
use super::wavefront::{RowJob, Shape, Wavefront};
use avocet_core::analysis::MbDecision;
use avocet_core::encoder::PictureJob;
use avocet_core::frame::{Picture, Plane};
use avocet_core::params::Geometry;
use std::sync::{Mutex, OnceLock};

/// Edge words per column: the row's last line, 16 luma samples and 8 of each chroma plane.
const WORDS: usize = 4;

#[derive(Debug)]
pub(super) struct Analyser {
    wf: Wavefront<WORDS>,
    /// One picture per worker: the rows it analysed, not deblocked.
    pictures: Vec<Picture>,
    /// One window per worker: the records of the row above, then of its own row so far, so
    /// the analysis reads its neighbours from one slice (`mb_a_b`).
    windows: Vec<Vec<MbDecision>>,
    /// Each macroblock's record, for the row below and the slice's entropy coding.
    cells: Vec<OnceLock<MbDecision>>,
}

impl Analyser {
    pub(super) fn new(geo: &Geometry) -> Analyser {
        Analyser {
            wf: Wavefront::new(Shape::ANALYSIS, geo.mb_height(), geo.mb_width()),
            pictures: Vec::new(),
            windows: Vec::new(),
            cells: (0..geo.mb_count()).map(|_| OnceLock::new()).collect(),
        }
    }

    pub(super) fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// Every macroblock's record, once `run` has returned.
    pub(super) fn cells(&self) -> &[OnceLock<MbDecision>] {
        &self.cells
    }

    /// Analyses every macroblock of `job` on up to `threads` threads into the workers'
    /// pictures and `decisions` (not yet settled); returns the picture that holds each row.
    pub(super) fn run(
        &mut self,
        job: &PictureJob<'_>,
        decisions: &mut [MbDecision],
        codings: &Codings,
        threads: usize,
    ) -> Vec<usize> {
        let geo = job.geometry();
        let (w, rows) = (geo.mb_width(), geo.mb_height());
        let n = threads.min(rows);
        while self.pictures.len() < n {
            self.pictures.push(Picture::new(geo));
            self.windows.push(vec![decisions[0].clone(); 2 * w]);
        }
        for cell in &mut self.cells {
            cell.take();
        }
        self.wf.reset();
        let spans = job.slices();
        let starts_slice = |r: usize| spans[codings.slice_of(r)].first_mb == r * w;
        let rows_out: Vec<Mutex<Option<&mut [MbDecision]>>> =
            decisions.chunks_mut(w).map(|c| Mutex::new(Some(c))).collect();
        let workers = Mutex::new(self.pictures.iter_mut().zip(self.windows.iter_mut()).enumerate());
        let (wf, cells) = (&self.wf, &self.cells[..]);
        let done = on_threads(n, |_| {
            let (k, (pic, win)) = workers.lock().expect("workers").next().expect("a picture per worker");
            let mut mine = Vec::new();
            wf.work(|r| {
                let mut row = Row {
                    job,
                    si: codings.slice_of(r),
                    r,
                    pic: &mut *pic,
                    win: &mut win[..],
                    cells,
                };
                wf.run_row(r, !starts_slice(r), &mut row);
                codings.help(job, r, cells);
                let out = rows_out[r].lock().expect("row").take().expect("each row once");
                out.clone_from_slice(&win[w..]);
                mine.push(r);
            });
            (k, mine)
        });
        let mut owner = vec![0; rows];
        for (k, mine) in done {
            for r in mine {
                owner[r] = k;
            }
        }
        owner
    }
}

struct Row<'a, 'p> {
    job: &'a PictureJob<'p>,
    si: usize,
    r: usize,
    pic: &'a mut Picture,
    win: &'a mut [MbDecision],
    cells: &'a [OnceLock<MbDecision>],
}

impl Row<'_, '_> {
    fn width(&self) -> usize {
        self.win.len() / 2
    }
}

impl RowJob<WORDS> for Row<'_, '_> {
    /// Column `col` of the row above: its last line of samples, and its record.
    fn above(&mut self, col: usize, words: &[u64; WORDS]) {
        let (y, w) = (16 * self.r - 1, self.width());
        put(&mut self.pic.y, 16 * col, y, &words[..2]);
        put(&mut self.pic.cb, 8 * col, y / 2, &words[2..3]);
        put(&mut self.pic.cr, 8 * col, y / 2, &words[3..]);
        let above = self.cells[(self.r - 1) * w + col].get();
        self.win[col].clone_from(above.expect("a record is published before its edge"));
    }

    fn mb(&mut self, col: usize) {
        let w = self.width();
        let ctx = self.job.mb_ctx(self.si, self.r * w + col);
        let out = self.job.analyse(&ctx, self.pic, &self.win[..w + col]);
        self.job.store(self.pic, &ctx, &out.recon);
        let fresh = self.cells[ctx.addr].set(out.decision.clone());
        assert!(fresh.is_ok(), "each macroblock is analysed once");
        self.win[w + col] = out.decision;
    }

    /// The row's last line in column `col`, final once the macroblock is constructed.
    fn edge(&self, col: usize) -> [u64; WORDS] {
        let y = 16 * self.r + 15;
        let mut words = [0u64; WORDS];
        get(&self.pic.y, 16 * col, y, &mut words[..2]);
        get(&self.pic.cb, 8 * col, y / 2, &mut words[2..3]);
        get(&self.pic.cr, 8 * col, y / 2, &mut words[3..]);
        words
    }
}

/// Samples x.. of line y as words of 8.
fn get(p: &Plane, x: usize, y: usize, words: &mut [u64]) {
    for (i, w) in words.iter_mut().enumerate() {
        let at = x + 8 * i;
        *w = u64::from_ne_bytes(p.row(y)[at..at + 8].try_into().expect("8 samples"));
    }
}

fn put(p: &mut Plane, x: usize, y: usize, words: &[u64]) {
    for (i, w) in words.iter().enumerate() {
        let at = x + 8 * i;
        p.row_mut(y)[at..at + 8].copy_from_slice(&w.to_ne_bytes());
    }
}
