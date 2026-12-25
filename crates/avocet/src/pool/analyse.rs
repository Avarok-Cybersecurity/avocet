//! Phase 1: analysis as a row wavefront (`Shape::ANALYSIS`): macroblock (x, y) starts once
//! (x + 1, y - 1) is constructed, the top-right neighbour of 6.4.11. Each worker analyses
//! the rows it claims into its own picture. What a row reads of the row above arrives as
//! that row publishes it, as edge words: per column the last line of constructed samples
//! and the macroblock's context entry (design 23.3). Each macroblock's decision record goes
//! to a write-once cell for the slice's entropy coding. A slice's first row reads nothing
//! above it and does not wait, so slices run side by side as well.

use super::entropy::Codings;
use super::on_threads;
use super::wavefront::{RowJob, Shape, Wavefront};
use avocet_core::analysis::{CtxEntry, MbDecision, MbEntries, NbRow};
use avocet_core::encoder::PictureJob;
use avocet_core::frame::{Picture, Plane};
use avocet_core::params::Geometry;
use std::sync::{Mutex, OnceLock};

/// Edge words per column: the row's last line (16 luma samples and 8 of each chroma plane,
/// `SAMPLE_WORDS`), then the context entry.
const SAMPLE_WORDS: usize = 4;
const WORDS: usize = SAMPLE_WORDS + 6;

#[derive(Debug)]
pub(super) struct Analyser {
    wf: Wavefront<WORDS>,
    /// One picture per worker: the rows it analysed, not deblocked.
    pictures: Vec<Picture>,
    /// One context row per worker, and the records of the row it is analysing.
    windows: Vec<(NbRow, Vec<MbDecision>)>,
    /// Each macroblock's record, for the slice's entropy coding.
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
            self.windows.push((NbRow::new(w), vec![decisions[0].clone(); w]));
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
            let (k, (pic, (nb, records))) = workers.lock().expect("workers").next().expect("a picture per worker");
            let mut mine = Vec::new();
            wf.work(|r| {
                let mut row = Row {
                    job,
                    si: codings.slice_of(r),
                    r,
                    w,
                    pic: &mut *pic,
                    nb: &mut *nb,
                    records: &mut records[..],
                    cells,
                };
                wf.run_row(r, !starts_slice(r), &mut row);
                codings.help(job, r, cells);
                let out = rows_out[r].lock().expect("row").take().expect("each row once");
                out.clone_from_slice(records);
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
    w: usize,
    pic: &'a mut Picture,
    nb: &'a mut NbRow,
    records: &'a mut [MbDecision],
    cells: &'a [OnceLock<MbDecision>],
}

impl RowJob<WORDS> for Row<'_, '_> {
    /// Column `col` of the row above: its last line of samples, and its context entry.
    fn above(&mut self, col: usize, words: &[u64; WORDS]) {
        let y = 16 * self.r - 1;
        put(&mut self.pic.y, 16 * col, y, &words[..2]);
        put(&mut self.pic.cb, 8 * col, y / 2, &words[2..3]);
        put(&mut self.pic.cr, 8 * col, y / 2, &words[3..SAMPLE_WORDS]);
        let entry = words[SAMPLE_WORDS..].try_into().expect("six words");
        self.nb.put_above(col, CtxEntry::from_words(entry));
    }

    fn mb(&mut self, col: usize) {
        let ctx = self.job.mb_ctx(self.si, self.r * self.w + col);
        let out = self.job.analyse(&ctx, self.pic, &self.nb.window(&ctx));
        self.job.store(self.pic, &ctx, &out.recon);
        self.nb.store(col, &MbEntries::of(&out.decision));
        let fresh = self.cells[ctx.addr].set(out.decision.clone());
        assert!(fresh.is_ok(), "each macroblock is analysed once");
        self.records[col] = out.decision;
    }

    /// The row's last line and context entry in column `col`, final once the macroblock
    /// is constructed.
    fn edge(&self, col: usize) -> [u64; WORDS] {
        let y = 16 * self.r + 15;
        let mut words = [0u64; WORDS];
        get(&self.pic.y, 16 * col, y, &mut words[..2]);
        get(&self.pic.cb, 8 * col, y / 2, &mut words[2..3]);
        get(&self.pic.cr, 8 * col, y / 2, &mut words[3..SAMPLE_WORDS]);
        words[SAMPLE_WORDS..].copy_from_slice(&self.nb.entry(col).to_words());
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
