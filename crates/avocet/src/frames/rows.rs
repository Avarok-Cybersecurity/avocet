//! The row chain of a picture, one task on one thread (design 23.3 mode c, 23b steps 12 and
//! 14). Before macroblock row r it waits until each reference, of both lists, has
//! `ref_rows_needed(r)` rows final (a B picture reads the co-located motion of those rows too); then it codes the row in one pass, each macroblock analysed, constructed into the
//! output picture and its syntax written while it is in cache; then it deblocks the row
//! above in place and publishes the rows now final to the pictures that predict from this
//! one. Nothing is handed to another thread and no second picture is kept.
//!
//! Every step is what `Sequential` does on the same inputs, in an order that changes none of
//! them: the analysis of row r reads the unfiltered samples of its own row and the last line
//! of row r - 1, and row r - 1 is deblocked only once row r is coded; deblocking row r - 1
//! changes no sample of row r. Records come from the slice coder, settled as it codes, as
//! `PictureJob::code_slice` takes them; deblocking row r - 1 reads only the records of the
//! rows coded before it. A slice starts with a new neighbour row, as `code_slice` does.

use super::code::Lists;
use super::shared::Publisher;
use avocet_core::analysis::{MbCtx, MbRecord, MbState, NbRow, Window};
use avocet_core::encoder::{CodedSlice, PictureJob, SliceCoder};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::ref_rows_needed;
use std::ops::Range;

/// Codes, deblocks and publishes every row of `job` into `recon` and `records` (one per
/// macroblock); returns the coded slices in address order.
pub(crate) fn code(
    job: &PictureJob<'_>,
    lists: &Lists,
    recon: &mut Picture,
    records: &mut [MbRecord],
    mut publisher: Option<&mut Publisher>,
) -> Vec<CodedSlice> {
    let (w, rows) = (job.geometry().mb_width(), job.geometry().mb_height());
    let filters = job.filters();
    let (mut chain, mut published) = (Chain::new(job), 0);
    for r in 0..rows {
        for reference in lists.0.iter().chain(&lists.1) {
            reference.wait_rows(ref_rows_needed(r, rows));
        }
        chain.code(job, r * w..(r + 1) * w, lists, recon, records);
        if job.deblocks() && r > 0 {
            deblock_row(job, recon, &filters, records, r - 1);
        }
        // Rows final: below r - 1 with the loop filter (row r - 1's last lines wait for row
        // r's filtering), below r without (the half-sample planes need three lines past the
        // rows they publish, final already).
        let k = if job.deblocks() { r.saturating_sub(1) } else { r };
        if let Some(p) = publisher.as_deref_mut()
            && k > published
        {
            p.publish(recon, records, k);
            published = k;
        }
    }
    if job.deblocks() {
        deblock_row(job, recon, &filters, records, rows - 1);
    }
    chain.finish()
}

/// The coding state that runs along a picture: the slice and its coder, the neighbour row and
/// the macroblock in progress.
struct Chain {
    si: usize,
    coder: SliceCoder,
    nb: NbRow,
    mb: MbState,
    coded: Vec<CodedSlice>,
}

impl Chain {
    fn new(job: &PictureJob<'_>) -> Chain {
        Chain {
            si: 0,
            coder: job.slice_coder(0),
            nb: NbRow::new(job.geometry().mb_width()),
            mb: MbState::new(),
            coded: Vec::with_capacity(job.slices().len()),
        }
    }

    /// Codes the macroblocks `addrs` (the next ones in address order, within a row: one, a
    /// few or the whole row give the same result) into `recon` and `records`.
    fn code(
        &mut self,
        job: &PictureJob<'_>,
        addrs: Range<usize>,
        lists: &Lists,
        recon: &mut Picture,
        records: &mut [MbRecord],
    ) {
        let spans = job.slices();
        if self.si + 1 < spans.len() && spans[self.si + 1].first_mb <= addrs.start {
            let next = job.slice_coder(self.si + 1);
            self.coded.push(std::mem::replace(&mut self.coder, next).finish());
            (self.si, self.nb) = (self.si + 1, NbRow::new(job.geometry().mb_width()));
        }
        for (addr, record) in addrs.clone().zip(&mut records[addrs]) {
            let ctx = job.mb_ctx(self.si, addr);
            let win = self.nb.window(&ctx);
            analyse_mb(job, &ctx, recon, &win, lists, &mut self.mb);
            job.store(recon, &ctx, &self.mb.recon);
            let entries = self.coder.code(&ctx, &win, &mut self.mb);
            self.nb.store(ctx.mb_x, &entries);
            *record = MbRecord::of(&self.mb.head);
        }
    }

    fn finish(mut self) -> Vec<CodedSlice> {
        self.coded.push(self.coder.finish());
        self.coded
    }
}

fn deblock_row(
    job: &PictureJob<'_>,
    recon: &mut Picture,
    filters: &[avocet_core::deblock::SliceFilter<'_>],
    records: &[MbRecord],
    r: usize,
) {
    let w = job.geometry().mb_width();
    for addr in r * w..(r + 1) * w {
        job.deblock_mb(recon, 16 * r, filters, records, addr);
    }
}

/// Analyses one macroblock with its references lent for the macroblock only, so a
/// producer publishing rows waits for one macroblock at most.
fn analyse_mb(job: &PictureJob<'_>, ctx: &MbCtx, recon: &Picture, win: &Window, lists: &Lists, out: &mut MbState) {
    match (&lists.0[..], &lists.1[..]) {
        ([], []) => job.analyse_with(ctx, recon, win, (&[], &[]), out),
        ([one], []) => {
            let g = one.read();
            job.analyse_with(ctx, recon, win, (&[&*g], &[]), out)
        }
        ([a], [b]) => {
            let (ga, gb) = (a.read(), b.read());
            job.analyse_with(ctx, recon, win, (&[&*ga], &[&*gb]), out)
        }
        (l0, l1) => {
            let (g0, g1): (Vec<_>, Vec<_>) = (
                l0.iter().map(|r| r.read()).collect(),
                l1.iter().map(|r| r.read()).collect(),
            );
            let p0: Vec<&RefPicture> = g0.iter().map(|g| &**g).collect();
            let p1: Vec<&RefPicture> = g1.iter().map(|g| &**g).collect();
            job.analyse_with(ctx, recon, win, (&p0, &p1), out)
        }
    }
}
