//! A reference picture while its producer is still constructing it (design 20). The
//! producer publishes it macroblock row by macroblock row; `progress` counts the rows whose
//! samples are final for every reader:
//!
//! - k published rows mean luma rows below 16k, the half-sample planes' rows below 16k and
//!   chroma rows below 8k are final (`inter::ref_rows_needed` names the k a macroblock row
//!   of a later picture needs), and `rows` (the picture's macroblock rows) means everything
//!   is, borders and co-located motion included.
//!
//! The producer builds the rows straight into the shared picture under its write lock (23.3:
//! one write per row, no copy): the samples it has, then the half-sample band, which needs
//! three luma rows past the band it computes; it copies luma rows up to 16k + 3 (final
//! already: deblocking changes no line of a row above its last three once the row below has
//! been coded). Readers hold the read lock for one macroblock at a time, so they wait for
//! one row's build at most, and the producer for one macroblock.

use crate::pool::progress::{Aborted, Progress, Then};
use avocet_core::analysis::MbRecord;
use avocet_core::frame::{Picture, RefMeta, RefPicture};
use avocet_core::inter::interp::half_planes_band_with;
use std::ops::Range;
use std::sync::{Arc, RwLock};

pub(crate) struct SharedRef {
    pub meta: RefMeta,
    pic: RwLock<RefPicture>,
    progress: Progress,
    rows: u32,
}

impl std::fmt::Debug for SharedRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedRef")
            .field("meta", &self.meta)
            .field("rows", &self.rows)
            .finish()
    }
}

impl SharedRef {
    pub(crate) fn new(meta: RefMeta, storage: RefPicture, mb_rows: usize) -> Arc<SharedRef> {
        Arc::new(SharedRef {
            meta,
            pic: RwLock::new(storage),
            progress: Progress::new(),
            rows: u32::try_from(mb_rows).expect("macroblock rows fit u32"),
        })
    }

    /// Whether `rows` macroblock rows are final.
    ///
    /// # Panics
    /// If the producer failed.
    pub(crate) fn has_rows(&self, rows: usize) -> bool {
        let need = u32::try_from(rows).expect("macroblock rows fit u32");
        self.progress
            .reached(need)
            .unwrap_or_else(|Aborted| panic!("the frame thread of a reference failed"))
    }

    /// How many macroblock rows are final now (all of them: the picture is complete, borders
    /// included).
    pub(crate) fn final_rows(&self) -> usize {
        self.progress
            .count()
            .unwrap_or_else(|Aborted| panic!("the frame thread of a reference failed")) as usize
    }

    /// Runs `then` once `rows` macroblock rows are final or the producer has failed (`then`
    /// finds out with `has_rows`).
    pub(crate) fn when_rows(&self, rows: usize, then: Then) {
        self.progress
            .when(u32::try_from(rows).expect("macroblock rows fit u32"), then);
    }

    /// The picture's macroblock rows.
    pub(crate) fn rows(&self) -> usize {
        self.rows as usize
    }

    /// The picture, for reading the final rows.
    pub(crate) fn read(&self) -> std::sync::RwLockReadGuard<'_, RefPicture> {
        self.pic.read().expect("reference lock")
    }

    /// The storage back once no picture reads it.
    pub(crate) fn into_storage(self: Arc<SharedRef>) -> Option<RefPicture> {
        Arc::into_inner(self).map(|s| s.pic.into_inner().expect("reference lock"))
    }
}

/// The producer's side of a `SharedRef`: how far it has built the shared picture.
#[derive(Debug)]
pub(crate) struct Publisher {
    shared: Arc<SharedRef>,
    /// Luma picture rows, chroma picture rows and padded half-sample rows built so far.
    luma: usize,
    chroma: usize,
    half: usize,
    /// Whether the picture keeps co-located motion (B pictures read it, by rows).
    col: bool,
    done: bool,
    /// The half-sample bands' intermediate rows, kept from band to band.
    scratch: Vec<i16>,
}

impl Publisher {
    /// `col`: whether B pictures will read the picture's co-located motion.
    pub(crate) fn new(shared: Arc<SharedRef>, col: bool) -> Publisher {
        let mut pic = shared.pic.write().expect("reference lock");
        (pic.frame_num, pic.id, pic.poc) = (shared.meta.frame_num, shared.meta.id, shared.meta.poc);
        pic.col.clear();
        drop(pic);
        Publisher {
            shared,
            luma: 0,
            chroma: 0,
            half: 0,
            col,
            done: false,
            scratch: Vec::new(),
        }
    }

    /// Publishes macroblock rows below `k` of `recon` (final up to luma row 16k + 3 and
    /// chroma row 8k) and their co-located motion from `records` (one per macroblock, those of
    /// the rows below `k` coded).
    pub(crate) fn publish(&mut self, recon: &Picture, records: &[MbRecord], k: usize) {
        let (h, ch) = (recon.y.height(), recon.cb.height());
        let shared = Arc::clone(&self.shared);
        let t0 = std::time::Instant::now();
        let mut pic = {
            let _l = crate::waits::enter(crate::waits::State::PublishLock);
            shared.pic.write().expect("reference lock")
        };
        crate::waits::slept(crate::waits::State::PublishLock);
        crate::waits::parked(crate::waits::State::PublishLock, t0.elapsed());
        let pad = pic.luma.pad();
        let luma = self.luma..(16 * k + 3).min(h);
        let chroma = self.chroma..(8 * k).min(ch);
        let half = self.half..pad + (16 * k).min(h);
        self.build(&mut pic, recon, luma, chroma, half);
        self.motion(&mut pic, records, k * records.len() / self.shared.rows as usize);
        drop(pic);
        self.shared.progress.publish(k as u32);
    }

    /// Publishes the whole picture, borders and co-located motion included.
    pub(crate) fn finish(mut self, recon: &Picture, records: &[MbRecord]) {
        let (h, ch) = (recon.y.height(), recon.cb.height());
        let shared = Arc::clone(&self.shared);
        let t0 = std::time::Instant::now();
        let mut pic = {
            let _l = crate::waits::enter(crate::waits::State::PublishLock);
            shared.pic.write().expect("reference lock")
        };
        crate::waits::slept(crate::waits::State::PublishLock);
        crate::waits::parked(crate::waits::State::PublishLock, t0.elapsed());
        let padded = pic.luma.data().len() / pic.luma.stride();
        self.build(&mut pic, recon, self.luma..h, self.chroma..ch, self.half..padded);
        self.motion(&mut pic, records, records.len());
        drop(pic);
        self.done = true;
        self.shared.progress.publish(self.shared.rows);
    }

    /// The co-located motion of the macroblocks below `end` into `l`.
    fn motion(&self, l: &mut RefPicture, records: &[MbRecord], end: usize) {
        if self.col {
            let from = l.col.len();
            l.col.extend(records[from..end].iter().map(MbRecord::corners));
        }
    }

    /// Builds the rows in the shared picture `l`, under its write lock: luma and chroma from
    /// `recon`, then the half-sample band. Readers read only rows already published.
    fn build(
        &mut self,
        l: &mut RefPicture,
        recon: &Picture,
        luma: Range<usize>,
        chroma: Range<usize>,
        half: Range<usize>,
    ) {
        l.luma.fill_rows(&recon.y, luma.clone());
        l.cb.fill_rows(&recon.cb, chroma.clone());
        l.cr.fill_rows(&recon.cr, chroma.clone());
        let s = l.luma.stride();
        let band = half.start * s..half.end * s;
        let (hh, hv, hc) = (&mut l.half_h, &mut l.half_v, &mut l.half_c);
        half_planes_band_with(
            &l.luma,
            half.clone(),
            (
                &mut hh.data_mut()[band.clone()],
                &mut hv.data_mut()[band.clone()],
                &mut hc.data_mut()[band],
            ),
            &mut self.scratch,
        );
        (self.luma, self.chroma, self.half) = (luma.end, chroma.end, half.end);
    }
}

/// A producer that unwinds before `finish` marks its picture failed, so readers stop
/// waiting for it.
impl Drop for Publisher {
    fn drop(&mut self) {
        if !self.done {
            self.shared.progress.abort();
        }
    }
}
