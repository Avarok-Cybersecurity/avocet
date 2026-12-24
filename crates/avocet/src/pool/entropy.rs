//! Entropy coding behind the analysis wavefront. Each slice is coded by one `SliceCoder`
//! at a time, macroblock row by macroblock row in order, as soon as a row is analysed: a
//! worker that finishes a row codes every ready row of its slice, unless another worker
//! is already coding that slice (it then carries on with it). No thread waits for entropy
//! coding; what is left when the analysis ends is finished in the next phase.
//! Who codes a row, and when, does not change it: the coder takes the same settled
//! records, in the same order, as `PictureJob::write` takes them.

use avocet_core::analysis::MbDecision;
use avocet_core::encoder::{CodedSlice, PictureJob, SliceCoder};
use std::sync::{Mutex, OnceLock};

/// One slice's coding: its coder, its settled records so far, the rows it spans.
#[derive(Debug)]
pub(super) struct Coding {
    coder: SliceCoder,
    decisions: Vec<MbDecision>,
    rows: std::ops::Range<usize>,
}

/// The slices' codings, and in which slice each row is.
#[derive(Debug)]
pub(super) struct Codings {
    slices: Vec<Mutex<Option<Coding>>>,
    slice_of: Vec<usize>,
}

impl Codings {
    pub(super) fn new(job: &PictureJob<'_>) -> Codings {
        let w = job.geometry().mb_width();
        let spans = job.slices();
        let slices = (0..spans.len())
            .map(|si| {
                let s = spans[si];
                Mutex::new(Some(Coding {
                    coder: job.slice_coder(si),
                    decisions: Vec::with_capacity(s.mb_count),
                    rows: s.first_mb / w..(s.first_mb + s.mb_count) / w,
                }))
            })
            .collect();
        let slice_of = (0..job.geometry().mb_height())
            .map(|r| {
                spans
                    .iter()
                    .rposition(|s| s.first_mb <= r * w)
                    .expect("slice 0 starts at row 0")
            })
            .collect();
        Codings { slices, slice_of }
    }

    pub(super) fn slice_of(&self, row: usize) -> usize {
        self.slice_of[row]
    }

    /// Codes the ready rows of `row`'s slice, unless another worker is coding it. `cells`
    /// holds each analysed macroblock's record, every row's set in column order.
    pub(super) fn help(&self, job: &PictureJob<'_>, row: usize, cells: &[OnceLock<MbDecision>]) {
        if let Ok(mut held) = self.slices[self.slice_of[row]].try_lock()
            && let Some(c) = held.as_mut()
        {
            code_ready(job, c, cells);
        }
    }

    /// Finishes the slices left, one at a time, by whichever worker calls it first:
    /// every row is analysed by now. Returns the slices it coded.
    pub(super) fn finish(&self, job: &PictureJob<'_>, cells: &[OnceLock<MbDecision>]) -> Vec<(usize, CodedSlice)> {
        let mut out = Vec::new();
        for (si, slot) in self.slices.iter().enumerate() {
            let taken = slot.lock().expect("a slice's coding").take();
            if let Some(mut c) = taken {
                code_ready(job, &mut c, cells);
                out.push((si, c.coder.finish()));
            }
        }
        out
    }
}

/// Codes the slice's rows from the next uncoded one for as long as they are analysed.
fn code_ready(job: &PictureJob<'_>, c: &mut Coding, cells: &[OnceLock<MbDecision>]) {
    let (geo, w) = (job.geometry(), job.geometry().mb_width());
    loop {
        let row = c.rows.start + c.decisions.len() / w;
        // A row's cells are set in column order by one worker: its last set means all are.
        if row == c.rows.end || cells[row * w + w - 1].get().is_none() {
            break;
        }
        let at = c.decisions.len();
        c.decisions
            .extend((0..w).map(|x| cells[row * w + x].get().expect("set before the row's last").clone()));
        let (done, run) = c.decisions.split_at_mut(at);
        job.settle_after(run, done.last());
        c.coder.code(geo, &c.decisions);
    }
}
