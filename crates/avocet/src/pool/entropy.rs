//! Entropy coding behind the analysis wavefront. Each slice is coded by one `RowCoder` at a
//! time, macroblock row by macroblock row in order, as soon as a row is analysed: a worker
//! that finishes a row hands it over (`Handover`) and codes every ready row of its slice,
//! unless another worker is already coding that slice (it then carries on with it). No
//! thread waits for entropy coding; what is left when the analysis ends is finished in the
//! next phase. Who codes a row, and when, does not change it: the coder takes the same
//! macroblocks, in the same order, as `PictureJob::code_slice` codes them.

use avocet_core::encoder::{CodedSlice, PictureJob, RowCoder, RowSyntax};
use std::sync::Mutex;

/// The analysed rows no coder has taken yet, and the buffers they come back to: a picture
/// needs as many as rows wait at once.
#[derive(Debug)]
pub(super) struct Handover {
    ready: Vec<Mutex<Option<RowSyntax>>>,
    spare: Mutex<Vec<RowSyntax>>,
}

impl Handover {
    pub(super) fn new(rows: usize) -> Handover {
        Handover {
            ready: (0..rows).map(|_| Mutex::new(None)).collect(),
            spare: Mutex::new(Vec::new()),
        }
    }

    /// An empty buffer for a row.
    pub(super) fn buffer(&self) -> RowSyntax {
        let kept = self.spare.lock().expect("spare rows").pop();
        let mut row = kept.unwrap_or_default();
        row.clear();
        row
    }

    /// Hands row `r` over, whole.
    pub(super) fn put(&self, r: usize, row: RowSyntax) {
        let before = self.ready[r].lock().expect("a row").replace(row);
        assert!(before.is_none(), "each row is analysed once");
    }

    fn take(&self, r: usize) -> Option<RowSyntax> {
        self.ready[r].lock().expect("a row").take()
    }

    fn recycle(&self, row: RowSyntax) {
        self.spare.lock().expect("spare rows").push(row);
    }
}

/// One slice's coding: its coder and its rows not coded yet.
#[derive(Debug)]
struct Coding {
    coder: RowCoder,
    rows: std::ops::Range<usize>,
}

/// The slices' codings, and in which slice each row is.
#[derive(Debug)]
pub(super) struct Codings<'h> {
    handover: &'h Handover,
    slices: Vec<Mutex<Option<Coding>>>,
    slice_of: Vec<usize>,
}

impl<'h> Codings<'h> {
    pub(super) fn new(job: &PictureJob<'_>, handover: &'h Handover) -> Codings<'h> {
        let w = job.geometry().mb_width();
        let spans = job.slices();
        let slices = (0..spans.len())
            .map(|si| {
                let s = spans[si];
                Mutex::new(Some(Coding {
                    coder: RowCoder::new(job, si),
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
        Codings {
            handover,
            slices,
            slice_of,
        }
    }

    pub(super) fn slice_of(&self, row: usize) -> usize {
        self.slice_of[row]
    }

    pub(super) fn handover(&self) -> &Handover {
        self.handover
    }

    /// Codes the ready rows of `row`'s slice, unless another worker is coding it.
    pub(super) fn help(&self, job: &PictureJob<'_>, row: usize) {
        if let Ok(mut held) = self.slices[self.slice_of[row]].try_lock()
            && let Some(c) = held.as_mut()
        {
            self.code_ready(job, c);
        }
    }

    /// Finishes the slices left, one at a time, by whichever worker calls it first:
    /// every row is analysed by now. Returns the slices it coded.
    pub(super) fn finish(&self, job: &PictureJob<'_>) -> Vec<(usize, CodedSlice)> {
        let mut out = Vec::new();
        for (si, slot) in self.slices.iter().enumerate() {
            let taken = slot.lock().expect("a slice's coding").take();
            if let Some(mut c) = taken {
                self.code_ready(job, &mut c);
                out.push((si, c.coder.finish()));
            }
        }
        out
    }

    /// Codes the slice's rows from the next uncoded one for as long as they are analysed.
    fn code_ready(&self, job: &PictureJob<'_>, c: &mut Coding) {
        while !c.rows.is_empty()
            && let Some(row) = self.handover.take(c.rows.start)
        {
            c.coder.code(job, &row);
            self.handover.recycle(row);
            c.rows.start += 1;
        }
    }
}
