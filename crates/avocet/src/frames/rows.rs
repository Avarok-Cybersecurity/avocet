//! The row pipeline of an I or P picture, on two threads (design 20). The analyser waits,
//! before macroblock row r, until each reference has `ref_rows_needed(r)` rows final, then
//! analyses the row into a picture of its own, which stays unfiltered (what the analysis
//! of the row below reads), and hands the row's samples and syntax to the finisher. The
//! finisher copies the samples into the output picture, takes the row's settled records,
//! deblocks the row above, publishes the rows now final to the pictures that predict from
//! this one, and entropy-codes the row. The chain of pictures predicting from each other
//! thus advances at the speed of the analysis alone.
//!
//! Every step is the core's own function on the inputs `Sequential` gives it: the
//! analysis reads the prediction fields of the context entries of the macroblocks before it,
//! which no settled QP changes, and the samples unfiltered; the entropy coder settles QPs as
//! it codes, the loop filter reads records settled by the same rule; deblocking row r - 1
//! once row r is in place is deblocking in macroblock order.

use super::code::Storage;
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::{MbCtx, MbEntries, MbRecord, MbState, NbRow, Window};
use avocet_core::encoder::{CodedSlice, PictureJob, RowCoder, RowSyntax};
use avocet_core::frame::{Picture, Plane, RefPicture};
use avocet_core::inter::ref_rows_needed;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

/// What the analyser hands the finisher.
#[derive(Debug)]
pub(crate) enum Handoff {
    /// The picture's AQ offsets, before its rows.
    Start { offsets: Option<Vec<i8>> },
    /// Macroblock row `r`: its luma, Cb and Cr lines and its syntax, as analysed.
    Row {
        r: usize,
        samples: [Vec<u8>; 3],
        syntax: RowSyntax,
    },
    /// Every row is handed over; the analyser's storage comes back with the picture.
    Done { scratch: Picture },
}

/// The analyser: every row of `job` into `scratch` and one of `buffers`, each handed to
/// `to`.
pub(crate) fn analyse(
    job: &PictureJob<'_>,
    l0: &[Arc<SharedRef>],
    mut scratch: Picture,
    mut buffers: Vec<RowSyntax>,
    to: &Sender<Handoff>,
) {
    let (w, rows) = (job.geometry().mb_width(), job.geometry().mb_height());
    let spans = job.slices();
    let (mut si, mut nb, mut mb) = (0, NbRow::new(w), MbState::new());
    for r in 0..rows {
        while si + 1 < spans.len() && spans[si + 1].first_mb <= r * w {
            si += 1;
        }
        for reference in l0 {
            reference.wait_rows(ref_rows_needed(r, rows));
        }
        let mut syntax = buffers.pop().unwrap_or_default();
        syntax.clear();
        for addr in r * w..(r + 1) * w {
            let ctx = job.mb_ctx(si, addr);
            analyse_mb(job, &ctx, &scratch, &nb.window(&ctx), l0, &mut mb);
            job.store(&mut scratch, &ctx, &mb.recon);
            nb.store(ctx.mb_x, &MbEntries::of(&mb.head));
            syntax.push(&mb);
        }
        let samples = [
            lines(&scratch.y, 16 * r, 16),
            lines(&scratch.cb, 8 * r, 8),
            lines(&scratch.cr, 8 * r, 8),
        ];
        to.send(Handoff::Row { r, samples, syntax }).expect("the finisher");
    }
    to.send(Handoff::Done { scratch }).expect("the finisher");
}

/// The finisher: the handed rows into `recon` and `records`, coded, deblocked and
/// published; returns the coded slices and the storage, the analyser's included.
pub(crate) fn finish(
    job: &PictureJob<'_>,
    from: &Receiver<Handoff>,
    (mut recon, mut records): (Picture, Vec<MbRecord>),
    mut publisher: Option<&mut Publisher>,
) -> (Vec<CodedSlice>, Storage) {
    let geo = job.geometry();
    let (w, rows) = (geo.mb_width(), geo.mb_height());
    let spans = job.slices();
    let mut coders: Vec<_> = (0..spans.len()).map(|si| RowCoder::new(job, si)).collect();
    let mut spent = Vec::with_capacity(rows);
    let filters = job.filters();
    let (mut published, mut si) = (0, 0);
    for expect in 0..rows {
        let Handoff::Row { r, samples, syntax } = recv(from) else {
            panic!("row {expect} before the end");
        };
        assert_eq!(r, expect, "rows in order");
        while si + 1 < spans.len() && spans[si + 1].first_mb <= r * w {
            si += 1;
        }
        put_lines(&mut recon.y, 16 * r, &samples[0]);
        put_lines(&mut recon.cb, 8 * r, &samples[1]);
        put_lines(&mut recon.cr, 8 * r, &samples[2]);
        let row = r * w..(r + 1) * w;
        let (before, run) = records.split_at_mut(row.start);
        for (record, head) in run.iter_mut().zip(syntax.heads()) {
            *record = MbRecord::of(head);
        }
        let prev = (row.start > spans[si].first_mb).then(|| &before[row.start - 1]);
        job.settle_after(&mut run[..w], prev);
        if job.deblocks() && r > 0 {
            deblock_row(job, &mut recon, &filters, &records, r - 1);
        }
        // Rows final: below r - 1 with the loop filter (row r - 1's last lines wait for row
        // r's filtering), below r without (r is the row just put in place; the half-sample
        // planes need three lines past the rows they publish).
        let k = if job.deblocks() { r.saturating_sub(1) } else { r };
        if let Some(p) = publisher.as_deref_mut()
            && k > published
        {
            p.publish(&recon, k);
            published = k;
        }
        // Entropy coding last: the pictures waiting for the rows above do not wait for it.
        coders[si].code(job, &syntax);
        spent.push(syntax);
    }
    if job.deblocks() {
        deblock_row(job, &mut recon, &filters, &records, rows - 1);
    }
    let Handoff::Done { scratch } = from.recv().expect("the analyser") else {
        panic!("a row after the last");
    };
    let storage = Storage {
        recon,
        scratch,
        rows: spent,
        records,
    };
    (coders.into_iter().map(|c| c.finish()).collect(), storage)
}

/// The analyser's next hand-over.
fn recv(from: &Receiver<Handoff>) -> Handoff {
    if let Ok(h) = from.try_recv() {
        return h;
    }
    let _w = crate::waits::enter(crate::waits::State::Handoff);
    crate::waits::slept(crate::waits::State::Handoff);
    from.recv().expect("the analyser")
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

/// `n` lines of `p` from line `y` (fewer at the bottom of a picture whose height is not a
/// multiple of the macroblock's).
fn lines(p: &Plane, y: usize, n: usize) -> Vec<u8> {
    let w = p.width();
    p.data()[y * w..(y + n).min(p.height()) * w].to_vec()
}

fn put_lines(p: &mut Plane, y: usize, data: &[u8]) {
    let w = p.width();
    p.data_mut()[y * w..y * w + data.len()].copy_from_slice(data);
}

/// Analyses one macroblock with its references lent for the macroblock only, so a
/// producer publishing rows waits for one macroblock at most.
fn analyse_mb(
    job: &PictureJob<'_>,
    ctx: &MbCtx,
    recon: &Picture,
    win: &Window,
    l0: &[Arc<SharedRef>],
    out: &mut MbState,
) {
    match l0 {
        [] => job.analyse_with(ctx, recon, win, (&[], &[]), out),
        [one] => {
            let g = one.read();
            job.analyse_with(ctx, recon, win, (&[&*g], &[]), out)
        }
        many => {
            let guards: Vec<_> = many.iter().map(|r| r.read()).collect();
            let pics: Vec<&RefPicture> = guards.iter().map(|g| &**g).collect();
            job.analyse_with(ctx, recon, win, (&pics, &[]), out)
        }
    }
}
