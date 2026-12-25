//! The row pipeline of an I or P picture, on two threads (design 20). The analyser waits,
//! before macroblock row r, until each reference has `ref_rows_needed(r)` rows final, then
//! analyses the row into a picture of its own, which stays unfiltered (what the analysis
//! of the row below reads), and hands the row's samples and records to the finisher. The
//! finisher copies them into the output picture, settles and entropy-codes the row,
//! deblocks the row above and publishes the rows now final to the pictures that predict
//! from this one. The chain of pictures predicting from each other thus advances at the
//! speed of the analysis alone.
//!
//! Every step is the core's own function on the inputs `Sequential` gives it: the
//! analysis reads the context entries of the macroblocks before it (taken from unsettled
//! records, as `Sequential` settles a slice after analysing it) and the samples unfiltered;
//! the entropy coder and the loop filter read settled records; deblocking row r - 1 once
//! row r is in place is deblocking in macroblock order.

use super::code::Storage;
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::{MbCtx, MbDecision, MbEntries, MbOutcome, NbRow, Window};
use avocet_core::encoder::{CodedSlice, PictureJob};
use avocet_core::frame::{Picture, Plane, RefPicture};
use avocet_core::inter::ref_rows_needed;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

/// What the analyser hands the finisher.
#[derive(Debug)]
pub(crate) enum Handoff {
    /// The picture's AQ offsets, before its rows.
    Start { offsets: Option<Vec<i8>> },
    /// Macroblock row `r`: its luma, Cb and Cr lines and its records, as analysed.
    Row {
        r: usize,
        samples: [Vec<u8>; 3],
        records: Vec<MbDecision>,
    },
    /// Every row is handed over; the analyser's storage comes back with the picture.
    Done {
        scratch: Picture,
        analysed: Vec<MbDecision>,
    },
}

/// The analyser: every row of `job` into `scratch` and `analysed`, each handed to `to`.
pub(crate) fn analyse(
    job: &PictureJob<'_>,
    l0: &[Arc<SharedRef>],
    mut scratch: Picture,
    mut analysed: Vec<MbDecision>,
    to: &Sender<Handoff>,
) {
    let (w, rows) = (job.geometry().mb_width(), job.geometry().mb_height());
    let spans = job.slices();
    let (mut si, mut nb) = (0, NbRow::new(w));
    for r in 0..rows {
        while si + 1 < spans.len() && spans[si + 1].first_mb <= r * w {
            si += 1;
        }
        for reference in l0 {
            reference.wait_rows(ref_rows_needed(r, rows));
        }
        for (addr, record) in analysed.iter_mut().enumerate().skip(r * w).take(w) {
            let mb = job.mb_ctx(si, addr);
            let out = analyse_mb(job, &mb, &scratch, &nb.window(&mb), l0);
            job.store(&mut scratch, &mb, &out.recon);
            nb.store(mb.mb_x, &MbEntries::of(&out.decision));
            *record = out.decision;
        }
        let samples = [
            lines(&scratch.y, 16 * r, 16),
            lines(&scratch.cb, 8 * r, 8),
            lines(&scratch.cr, 8 * r, 8),
        ];
        let records = analysed[r * w..(r + 1) * w].to_vec();
        to.send(Handoff::Row { r, samples, records }).expect("the finisher");
    }
    to.send(Handoff::Done { scratch, analysed }).expect("the finisher");
}

/// The finisher: the handed rows into `recon` and `settled`, coded, deblocked and
/// published; returns the coded slices and the storage, the analyser's included.
pub(crate) fn finish(
    job: &PictureJob<'_>,
    from: &Receiver<Handoff>,
    (recon, settled): (Picture, Vec<MbDecision>),
    mut publisher: Option<&mut Publisher>,
) -> (Vec<CodedSlice>, Storage) {
    let geo = *job.geometry();
    let (w, rows) = (geo.mb_width(), geo.mb_height());
    let spans = job.slices();
    let mut coders: Vec<_> = (0..spans.len()).map(|si| job.slice_coder(si)).collect();
    let filters = job.filters();
    let (mut published, mut si) = (0, 0);
    let (mut recon, mut settled) = (recon, settled);
    for expect in 0..rows {
        let Handoff::Row { r, samples, records } = from.recv().expect("the analyser") else {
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
        settled[row.clone()].clone_from_slice(&records);
        let (before, run) = settled.split_at_mut(row.start);
        let prev = (row.start > spans[si].first_mb).then(|| &before[row.start - 1]);
        job.settle_after(&mut run[..w], prev);
        if job.deblocks() && r > 0 {
            deblock_row(job, &mut recon, &filters, &settled, r - 1);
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
        coders[si].code(&geo, &settled[spans[si].first_mb..row.end]);
    }
    if job.deblocks() {
        deblock_row(job, &mut recon, &filters, &settled, rows - 1);
    }
    let Handoff::Done { scratch, analysed } = from.recv().expect("the analyser") else {
        panic!("a row after the last");
    };
    let storage = Storage {
        recon,
        scratch,
        analysed,
        settled,
    };
    (coders.into_iter().map(|c| c.finish()).collect(), storage)
}

fn deblock_row(
    job: &PictureJob<'_>,
    recon: &mut Picture,
    filters: &[avocet_core::deblock::SliceFilter<'_>],
    settled: &[MbDecision],
    r: usize,
) {
    let w = job.geometry().mb_width();
    for addr in r * w..(r + 1) * w {
        job.deblock_mb(recon, 16 * r, filters, settled, addr);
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
fn analyse_mb(job: &PictureJob<'_>, mb: &MbCtx, recon: &Picture, win: &Window, l0: &[Arc<SharedRef>]) -> MbOutcome {
    match l0 {
        [] => job.analyse_with(mb, recon, win, (&[], &[])),
        [one] => {
            let g = one.read();
            job.analyse_with(mb, recon, win, (&[&*g], &[]))
        }
        many => {
            let guards: Vec<_> = many.iter().map(|r| r.read()).collect();
            let pics: Vec<&RefPicture> = guards.iter().map(|g| &**g).collect();
            job.analyse_with(mb, recon, win, (&pics, &[]))
        }
    }
}
