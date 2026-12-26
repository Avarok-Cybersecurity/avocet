//! A reference picture while its producer is still constructing it (design 20). The
//! producer publishes it macroblock row by macroblock row; `progress` counts the rows whose
//! samples are final for every reader:
//!
//! - k published rows mean luma rows below 16k, the half-sample planes' rows below 16k and
//!   chroma rows below 8k are final (`inter::ref_rows_needed` names the k a macroblock row
//!   of a later picture needs), and `rows` (the picture's macroblock rows) means everything
//!   is, borders and co-located motion included.
//!
//! The producer builds the rows in a picture of its own (`Publisher::local`): the
//! half-sample planes need three luma rows past the band they compute, so it copies luma
//! rows up to 16k + 3 (final already: deblocking changes no line of a row above its last
//! three once the row below has been analysed). It then copies the new rows into the shared
//! picture under the write lock (a few dozen microseconds), so readers, which hold the read
//! lock for one macroblock at a time, wait only for that copy. At the end it swaps the
//! whole picture in.

use crate::pool::progress::{Aborted, Progress};
use avocet_core::frame::{Picture, RefMeta, RefPicture};
use avocet_core::inter::BlockMotion;
use avocet_core::inter::interp::half_planes_band_with;
use std::ops::Range;
use std::sync::{Arc, Mutex, RwLock};

type Then = Box<dyn FnOnce() + Send + 'static>;

pub(crate) struct SharedRef {
    pub meta: RefMeta,
    pic: RwLock<RefPicture>,
    progress: Progress,
    rows: u32,
    /// What runs once the picture is complete (or its producer has failed); `None` after.
    then: Mutex<Option<Vec<Then>>>,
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
            then: Mutex::new(Some(Vec::new())),
        })
    }

    /// Runs `f` once the picture is complete or its producer has failed: now, if it is
    /// already, otherwise on the producer's thread when it is.
    pub(crate) fn when_complete(&self, f: impl FnOnce() + Send + 'static) {
        let mut then = self.then.lock().expect("completion list");
        match then.as_mut() {
            Some(list) => list.push(Box::new(f)),
            None => {
                drop(then);
                f();
            }
        }
    }

    /// Runs what waits for completion (the producer, once complete or failing).
    fn completed(&self) {
        let list = self.then.lock().expect("completion list").take();
        list.into_iter().flatten().for_each(|f| f());
    }

    /// Waits until `rows` macroblock rows are final (`progress`).
    ///
    /// # Panics
    /// If the producer failed.
    pub(crate) fn wait_rows(&self, rows: usize) {
        let _w = crate::waits::enter(if rows as u32 >= self.rows {
            crate::waits::State::RefWhole
        } else {
            crate::waits::State::RefRows
        });
        let need = u32::try_from(rows).expect("macroblock rows fit u32");
        self.progress
            .wait(need)
            .unwrap_or_else(|Aborted| panic!("the frame thread of a reference failed"));
    }

    /// Waits until the whole picture is final.
    pub(crate) fn wait_complete(&self) {
        self.wait_rows(self.rows as usize);
    }

    /// The picture, for reading the final rows.
    pub(crate) fn read(&self) -> std::sync::RwLockReadGuard<'_, RefPicture> {
        if let Ok(g) = self.pic.try_read() {
            return g;
        }
        let _w = crate::waits::enter(crate::waits::State::RefLock);
        crate::waits::slept(crate::waits::State::RefLock);
        self.pic.read().expect("reference lock")
    }

    /// The storage back once no picture reads it.
    pub(crate) fn into_storage(self: Arc<SharedRef>) -> Option<RefPicture> {
        Arc::into_inner(self).map(|s| s.pic.into_inner().expect("reference lock"))
    }
}

/// The producer's side of a `SharedRef`: what it has built and published so far.
#[derive(Debug)]
pub(crate) struct Publisher {
    shared: Arc<SharedRef>,
    /// The rows built so far (`None` once `finish` has moved them into the shared picture).
    local: Option<RefPicture>,
    /// Luma picture rows, chroma picture rows and padded half-sample rows built so far.
    luma: usize,
    chroma: usize,
    half: usize,
    done: bool,
    /// The half-sample bands' intermediate rows, kept from band to band.
    scratch: Vec<i16>,
}

impl Publisher {
    /// `local` is storage of the picture's size for the rows as they are built.
    pub(crate) fn new(shared: Arc<SharedRef>, mut local: RefPicture) -> Publisher {
        (local.frame_num, local.id, local.poc) = (shared.meta.frame_num, shared.meta.id, shared.meta.poc);
        local.col.clear();
        Publisher {
            shared,
            local: Some(local),
            luma: 0,
            chroma: 0,
            half: 0,
            done: false,
            scratch: Vec::new(),
        }
    }

    /// Publishes macroblock rows below `k` of `recon` (final up to luma row 16k + 3 and
    /// chroma row 8k).
    pub(crate) fn publish(&mut self, recon: &Picture, k: usize) {
        let (h, ch) = (recon.y.height(), recon.cb.height());
        let pad = self.local().luma.pad();
        let luma = self.luma..(16 * k + 3).min(h);
        let chroma = self.chroma..(8 * k).min(ch);
        let half = self.half..pad + (16 * k).min(h);
        self.build(recon, luma.clone(), chroma.clone(), half.clone());
        let mut shared = lock_for_publish(&self.shared.pic);
        copy_rows(self.local(), &mut shared, (luma, chroma, half));
        drop(shared);
        self.shared.progress.publish(k as u32);
    }

    /// Publishes the whole picture, borders and co-located motion `col` included, and gives
    /// back the storage the shared picture held until now.
    pub(crate) fn finish(mut self, recon: &Picture, col: impl Iterator<Item = [BlockMotion; 4]>) -> RefPicture {
        let (h, ch) = (recon.y.height(), recon.cb.height());
        let padded = self.local().luma.data().len() / self.local().luma.stride();
        self.build(recon, self.luma..h, self.chroma..ch, self.half..padded);
        let mut local = self.local.take().expect("not finished");
        local.col.extend(col);
        let mut shared = self.shared.pic.write().expect("reference lock");
        std::mem::swap(&mut *shared, &mut local);
        drop(shared);
        self.done = true;
        self.shared.progress.publish(self.shared.rows);
        self.shared.completed();
        local
    }

    fn local(&self) -> &RefPicture {
        self.local.as_ref().expect("not finished")
    }

    /// Builds the rows in `local`: luma and chroma from `recon`, then the half-sample band.
    fn build(&mut self, recon: &Picture, luma: Range<usize>, chroma: Range<usize>, half: Range<usize>) {
        let l = self.local.as_mut().expect("not finished");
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

fn lock_for_publish(pic: &RwLock<RefPicture>) -> std::sync::RwLockWriteGuard<'_, RefPicture> {
    if let Ok(g) = pic.try_write() {
        return g;
    }
    let _w = crate::waits::enter(crate::waits::State::PublishLock);
    crate::waits::slept(crate::waits::State::PublishLock);
    pic.write().expect("reference lock")
}

/// Copies the picture rows `luma` and `chroma` (with their side borders, and the top border
/// with row 0) and the padded half-sample rows `half` from `from` to `to`.
fn copy_rows(from: &RefPicture, to: &mut RefPicture, (luma, chroma, half): (Range<usize>, Range<usize>, Range<usize>)) {
    let padded = |p: &avocet_core::frame::PaddedPlane, r: &Range<usize>| {
        let s = p.stride();
        let top = if r.start == 0 && !r.is_empty() {
            0
        } else {
            p.pad() + r.start
        };
        top * s..(p.pad() + r.end) * s
    };
    let copy = |a: &avocet_core::frame::PaddedPlane, b: &mut avocet_core::frame::PaddedPlane, span: Range<usize>| {
        b.data_mut()[span.clone()].copy_from_slice(&a.data()[span]);
    };
    copy(&from.luma, &mut to.luma, padded(&from.luma, &luma));
    copy(&from.cb, &mut to.cb, padded(&from.cb, &chroma));
    copy(&from.cr, &mut to.cr, padded(&from.cr, &chroma));
    let s = from.luma.stride();
    for (a, b) in [
        (&from.half_h, &mut to.half_h),
        (&from.half_v, &mut to.half_v),
        (&from.half_c, &mut to.half_c),
    ] {
        copy(a, b, half.start * s..half.end * s);
    }
}

/// A producer that unwinds before `finish` marks its picture failed, so readers stop
/// waiting for it.
impl Drop for Publisher {
    fn drop(&mut self) {
        if !self.done {
            self.shared.progress.abort();
            self.shared.completed();
        }
    }
}
