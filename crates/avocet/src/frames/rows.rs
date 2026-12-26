//! The rows of a picture's chain (design 23.3 mode c, 23b steps 12 and 14; task.rs runs them).
//! Once each reference, of both lists, has the rows row r reads final (a B picture reads the
//! co-located motion of those rows too), the row is coded in one pass, each macroblock
//! analysed, constructed into the output picture and its syntax written while it is in cache;
//! then the row above is deblocked in place and the rows now final are published to the
//! pictures that predict from this one. Nothing is handed to another thread and no second
//! picture is kept.
//!
//! Every step is what `Sequential` does on the same inputs, in an order that changes none of
//! them: the analysis of row r reads the unfiltered samples of its own row and the last line
//! of row r - 1, and row r - 1 is deblocked only once row r is coded; deblocking row r - 1
//! changes no sample of row r. Records come from the slice coder, settled as it codes, as
//! `PictureJob::code_slice` takes them; deblocking row r - 1 reads only the records of the
//! rows coded before it. A slice starts with a new neighbour row, as `code_slice` does.

use super::code::Lists;
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::{MbCtx, MbRecord, MbState, NbRow, Window};
use avocet_core::deblock::SliceFilter;
use avocet_core::encoder::{CodedSlice, PictureJob, SliceCoder};
use avocet_core::frame::{Picture, RefPicture};
use std::ops::Range;
use std::sync::RwLockReadGuard;

/// Codes row `r` of `job` into `recon` and `records` (one per macroblock), deblocks the row
/// above (and, at the last row, this one) and publishes the rows now final to `publisher`,
/// which has `published` of them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn row(
    job: &PictureJob<'_>,
    chain: &mut Chain,
    r: usize,
    lists: &Lists,
    (recon, records): (&mut Picture, &mut [MbRecord]),
    filters: &[SliceFilter<'_>],
    publisher: Option<&mut Publisher>,
    published: &mut usize,
) {
    let (w, rows) = (job.geometry().mb_width(), job.geometry().mb_height());
    chain.code(job, r * w..(r + 1) * w, lists, recon, records);
    if job.deblocks() && r > 0 {
        deblock_row(job, recon, filters, records, r - 1);
    }
    // Rows final: below r - 1 with the loop filter (row r - 1's last lines wait for row r's
    // filtering), below r without (the half-sample planes need three lines past the rows they
    // publish, final already).
    let k = if job.deblocks() { r.saturating_sub(1) } else { r };
    if let Some(p) = publisher
        && k > *published
    {
        p.publish(recon, records, k);
        *published = k;
    }
    if job.deblocks() && r + 1 == rows {
        deblock_row(job, recon, filters, records, r);
    }
}

/// The coding state that runs along a picture: the slice and its coder, the neighbour row and
/// the macroblock in progress.
pub(crate) struct Chain {
    si: usize,
    coder: SliceCoder,
    nb: NbRow,
    mb: MbState,
    coded: Vec<CodedSlice>,
}

impl Chain {
    pub(crate) fn new(job: &PictureJob<'_>) -> Chain {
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

    pub(crate) fn finish(mut self) -> Vec<CodedSlice> {
        self.coded.push(self.coder.finish());
        self.coded
    }
}

fn deblock_row(job: &PictureJob<'_>, recon: &mut Picture, filters: &[SliceFilter<'_>], records: &[MbRecord], r: usize) {
    let w = job.geometry().mb_width();
    for addr in r * w..(r + 1) * w {
        job.deblock_mb(recon, 16 * r, filters, records, addr);
    }
}

/// Analyses one macroblock with its references lent for the macroblock only, so a
/// producer publishing rows waits for one macroblock at most. Several references are locked
/// in one order, by address, whatever the lists' order: two pictures' lists may order the same
/// references differently ([a, b] and [b, a]), and a reader holding one lock while it waits
/// behind a publisher's write on the other can close a cycle. A thread holds no reference lock
/// while it publishes, so readers that all lock in one order cannot. Reference identities are
/// reused, so they do not give that order.
fn analyse_mb(job: &PictureJob<'_>, ctx: &MbCtx, recon: &Picture, win: &Window, lists: &Lists, out: &mut MbState) {
    match (&lists.0[..], &lists.1[..]) {
        ([], []) => job.analyse_with(ctx, recon, win, (&[], &[]), out),
        ([one], []) => {
            let g = one.read();
            job.analyse_with(ctx, recon, win, (&[&*g], &[]), out)
        }
        ([a], [b]) if std::ptr::eq(&**a, &**b) => {
            let g = a.read();
            job.analyse_with(ctx, recon, win, (&[&*g], &[&*g]), out)
        }
        ([a], [b]) => {
            let (ga, gb) = if before(a, b) {
                let ga = a.read();
                (ga, b.read())
            } else {
                let gb = b.read();
                (a.read(), gb)
            };
            job.analyse_with(ctx, recon, win, (&[&*ga], &[&*gb]), out)
        }
        (l0, l1) => {
            let all: Vec<&SharedRef> = l0.iter().chain(l1).map(|r| &**r).collect();
            let mut order: Vec<usize> = (0..all.len()).collect();
            order.sort_by_key(|&i| lock_key(all[i]));
            let mut guards: Vec<Option<RwLockReadGuard<'_, RefPicture>>> = all.iter().map(|_| None).collect();
            for i in order {
                // A picture listed twice is locked once, at its first place.
                if !(0..i).any(|j| std::ptr::eq(all[j], all[i])) {
                    guards[i] = Some(all[i].read());
                }
            }
            let pic = |i: usize| -> &RefPicture {
                let j = (0..=i).find(|&j| std::ptr::eq(all[j], all[i])).expect("itself");
                guards[j].as_deref().expect("locked")
            };
            let p0: Vec<&RefPicture> = (0..l0.len()).map(pic).collect();
            let p1: Vec<&RefPicture> = (l0.len()..all.len()).map(pic).collect();
            job.analyse_with(ctx, recon, win, (&p0, &p1), out)
        }
    }
}

/// The order every picture takes reference locks in: the references' addresses. The lists
/// hold their references' `Arc`s for the whole macroblock, so no reference moves or is freed
/// (and no address is reused) while its lock is held or awaited, and every taker sorts the same
/// pictures by the same key.
fn lock_key(r: &SharedRef) -> usize {
    std::ptr::from_ref(r).addr()
}

fn before(a: &SharedRef, b: &SharedRef) -> bool {
    lock_key(a) < lock_key(b)
}
