//! Phase 2: deblocking (8.7) as a row wavefront. The filter must see macroblocks in address
//! order: a row's top edges read and change the bottom lines of the row above, after every
//! edge of the macroblocks above them, so rows cannot be split into independent bands.
//! Macroblock (x, y) only has to wait for (x + 1, y - 1): the next one above it is the last
//! to change the samples it reads. So each row runs in a private strip (its 16 luma lines,
//! the 4 above them and 4 more above that the filter's reach reads), one macroblock behind
//! the row above, and receives the final bottom lines of each column of the row above
//! through the wavefront's edge words.
//!
//! A row's strip is written back as a band of the picture: the lines it is the last to
//! change, from 4 above the row (its top edge changes 3 of them) to 4 above its bottom
//! (the next row changes the rest). Bands are disjoint, so every worker writes its own.

use super::on_threads;
use super::wavefront::{RowJob, Shape, Wavefront};
use avocet_core::analysis::MbDecision;
use avocet_core::deblock::SliceFilter;
use avocet_core::encoder::PictureJob;
use avocet_core::frame::{Picture, Plane};
use avocet_core::params::Geometry;
use std::sync::Mutex;

/// Strip lines above the row: luma 8 (4 the filter reads and changes, 4 more of its reach),
/// chroma half that.
const ABOVE: usize = 8;
/// Edge words per column: 4 luma lines of 16 samples, and 4 lines of 8 of each chroma plane.
const WORDS: usize = 16;

#[derive(Debug)]
pub(super) struct Deblocker {
    wf: Wavefront<WORDS>,
    /// One strip per worker, reused row after row.
    strips: Vec<Picture>,
}

/// The lines of one row's band, in the picture.
struct Band<'p> {
    y: &'p mut [u8],
    cb: &'p mut [u8],
    cr: &'p mut [u8],
}

impl Deblocker {
    pub(super) fn new(geo: &Geometry) -> Deblocker {
        Deblocker {
            wf: Wavefront::new(Shape::DEBLOCK, geo.mb_height(), geo.mb_width()),
            strips: Vec::new(),
        }
    }

    /// Deblocks the picture whose row r is in `sources[r]` (not yet filtered) into `recon`
    /// on up to `threads` threads, each of which first runs `first` (work to overlap with
    /// deblocking: the slices' entropy coding) and returns what it gave.
    pub(super) fn run<T: Send>(
        &mut self,
        job: &PictureJob<'_>,
        sources: &[&Picture],
        decisions: &[MbDecision],
        recon: &mut Picture,
        threads: usize,
        first: impl Fn() -> T + Sync,
    ) -> Vec<T> {
        let geo = job.geometry();
        let (w, rows) = (geo.mb_width(), geo.mb_height());
        let n = threads.min(rows);
        while self.strips.len() < n {
            self.strips.push(Picture {
                y: Plane::new(16 * w, ABOVE + 16),
                cb: Plane::new(8 * w, ABOVE / 2 + 8),
                cr: Plane::new(8 * w, ABOVE / 2 + 8),
            });
        }
        self.wf.reset();
        let (wf, strips) = (&self.wf, Mutex::new(self.strips.iter_mut()));
        let bands: Vec<Mutex<Option<Band<'_>>>> = bands(recon, rows).into_iter().map(|b| Mutex::new(Some(b))).collect();
        let filters = job.filters();
        on_threads(n, |_| {
            let done = first();
            let strip = strips.lock().expect("strips").next().expect("a strip per worker");
            wf.work(|r| {
                copy_in(strip, sources[r], r);
                let mut row = Row {
                    job,
                    filters: &filters,
                    decisions,
                    strip: &mut *strip,
                    r,
                };
                wf.run_row(r, true, &mut row);
                let band = bands[r].lock().expect("band").take().expect("each band once");
                write_back(strip, band, r, rows);
            });
            done
        })
    }
}

struct Row<'a, 'p> {
    job: &'a PictureJob<'p>,
    filters: &'a [SliceFilter<'a>],
    decisions: &'a [MbDecision],
    strip: &'a mut Picture,
    r: usize,
}

impl RowJob<WORDS> for Row<'_, '_> {
    /// The final last 4 lines of the row above in column `col`, above the row's own.
    fn above(&mut self, col: usize, words: &[u64; WORDS]) {
        let (y, c) = (ABOVE - 4, ABOVE / 2 - 4);
        unpack(&mut self.strip.y, 16 * col, y, 16, &words[..8]);
        unpack(&mut self.strip.cb, 8 * col, c, 8, &words[8..12]);
        unpack(&mut self.strip.cr, 8 * col, c, 8, &words[12..]);
    }

    fn mb(&mut self, col: usize) {
        let addr = self.r * self.job.geometry().mb_width() + col;
        self.job
            .deblock_mb(self.strip, ABOVE, self.filters, self.decisions, addr);
    }

    /// The row's last 4 luma and chroma lines in column `col`: final as far as this row
    /// goes once the macroblock to the right is done; the row below filters them on.
    fn edge(&self, col: usize) -> [u64; WORDS] {
        let mut words = [0u64; WORDS];
        let (y, c) = (ABOVE + 12, ABOVE / 2 + 4);
        pack(&self.strip.y, 16 * col, y, 16, &mut words[..8]);
        pack(&self.strip.cb, 8 * col, c, 8, &mut words[8..12]);
        pack(&self.strip.cr, 8 * col, c, 8, &mut words[12..]);
        words
    }
}

/// 4 lines of `n` samples at (x, y) as words, line after line.
fn pack(p: &Plane, x: usize, y: usize, n: usize, words: &mut [u64]) {
    let per = n / 8;
    for (i, w) in words.iter_mut().enumerate() {
        let (line, k) = (y + i / per, x + 8 * (i % per));
        *w = u64::from_ne_bytes(p.row(line)[k..k + 8].try_into().expect("8 samples"));
    }
}

fn unpack(p: &mut Plane, x: usize, y: usize, n: usize, words: &[u64]) {
    let per = n / 8;
    for (i, w) in words.iter().enumerate() {
        let (line, k) = (y + i / per, x + 8 * (i % per));
        p.row_mut(line)[k..k + 8].copy_from_slice(&w.to_ne_bytes());
    }
}

/// Row `r`'s own lines, not yet filtered, from the picture its slice was analysed into.
fn copy_in(strip: &mut Picture, src: &Picture, r: usize) {
    for i in 0..16 {
        strip.y.row_mut(ABOVE + i).copy_from_slice(src.y.row(16 * r + i));
    }
    for i in 0..8 {
        strip.cb.row_mut(ABOVE / 2 + i).copy_from_slice(src.cb.row(8 * r + i));
        strip.cr.row_mut(ABOVE / 2 + i).copy_from_slice(src.cr.row(8 * r + i));
    }
}

/// The lines of row `r`'s band in a plane whose macroblock rows are `mb` lines high: from
/// 4 above the row (0 for the first) to 4 above its end (the picture's end for the last).
fn band_lines(r: usize, rows: usize, mb: usize) -> (usize, usize) {
    let lo = if r == 0 { 0 } else { mb * r - 4 };
    let hi = if r + 1 == rows { mb * rows } else { mb * (r + 1) - 4 };
    (lo, hi)
}

/// `recon` cut into the rows' bands.
fn bands(recon: &mut Picture, rows: usize) -> Vec<Band<'_>> {
    let (y, cb, cr) = (
        cut(&mut recon.y, 16, rows),
        cut(&mut recon.cb, 8, rows),
        cut(&mut recon.cr, 8, rows),
    );
    y.into_iter()
        .zip(cb)
        .zip(cr)
        .map(|((y, cb), cr)| Band { y, cb, cr })
        .collect()
}

/// A plane with macroblock rows `mb` lines high cut into the rows' bands.
fn cut(plane: &mut Plane, mb: usize, rows: usize) -> Vec<&mut [u8]> {
    let width = plane.width();
    let mut rest = plane.data_mut();
    let mut out = Vec::with_capacity(rows);
    for r in 0..rows {
        let (lo, hi) = band_lines(r, rows, mb);
        let (band, tail) = std::mem::take(&mut rest).split_at_mut((hi - lo) * width);
        out.push(band);
        rest = tail;
    }
    assert!(rest.is_empty(), "the bands cover the plane");
    out
}

fn write_back(strip: &Picture, band: Band<'_>, r: usize, rows: usize) {
    let put = |out: &mut [u8], p: &Plane, mb: usize, above: usize| {
        let (lo, hi) = band_lines(r, rows, mb);
        let width = p.width();
        for (i, line) in (lo..hi).enumerate() {
            out[i * width..(i + 1) * width].copy_from_slice(p.row(line + above - mb * r));
        }
    };
    put(band.y, &strip.y, 16, ABOVE);
    put(band.cb, &strip.cb, 8, ABOVE / 2);
    put(band.cr, &strip.cr, 8, ABOVE / 2);
}
