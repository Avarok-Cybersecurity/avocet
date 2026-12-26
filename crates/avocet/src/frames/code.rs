//! The jobs of one picture (design 23.3 mode c). An I or P picture is one task, its row
//! chain (rows.rs). A B picture (never a reference here) is one too: it waits for its
//! references to be complete and is coded as `Sequential` codes it.

use super::rows;
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::MbRecord;
use avocet_core::analysis::weights::weighted_copy;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{Context, FrameSummary, FrameTask, Sequential};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::params::Geometry;
use std::sync::{Arc, RwLockReadGuard};

/// The storage a picture is constructed in.
#[derive(Debug)]
pub(crate) struct Storage {
    /// The picture as a decoder outputs it.
    pub recon: Picture,
    /// One record per macroblock.
    pub records: Vec<MbRecord>,
}

impl Storage {
    /// New storage around the output picture `recon` (on the thread that first needs it).
    pub fn new(geo: &Geometry, recon: Picture) -> Storage {
        Storage {
            recon,
            records: vec![MbRecord::BLANK; geo.mb_count()],
        }
    }
}

/// A coded picture and the storage it used.
#[derive(Debug)]
pub(crate) struct Coded {
    pub nals: NalBuffer,
    pub summary: FrameSummary,
    pub storage: Storage,
}

/// The references of a picture, by list.
pub(crate) type Lists = (Vec<Arc<SharedRef>>, Vec<Arc<SharedRef>>);

/// An I or P picture: `task` at `qp` from RefPicList0 `l0`, its rows coded, deblocked and
/// published into `publisher` if the picture becomes a reference, then the access unit.
pub(crate) fn code_ip(
    ctx: &Context,
    task: &FrameTask,
    qp: u8,
    l0: &[Arc<SharedRef>],
    mut publisher: Option<Publisher>,
    mut storage: Storage,
) -> Coded {
    let offsets = ctx.aq_offsets(&task.src);
    // A weighted picture's search reads RefPicList0[0] weighted: the copy waits for the
    // whole reference.
    let mut weighted = None;
    if !task.weights.is_none() {
        l0[0].wait_complete();
        weighted_copy(&l0[0].read(), &task.weights, &mut weighted);
    }
    let job = ctx.job(task, qp, offsets.as_deref(), &[], &[], weighted.as_ref());
    let coded = rows::code(&job, l0, &mut storage.recon, &mut storage.records, publisher.as_mut());
    if let Some(p) = publisher {
        let col = (ctx.params().bframes > 0).then(|| storage.records.iter().map(MbRecord::corners));
        p.finish(&storage.recon, col.into_iter().flatten());
    }
    let (nals, summary) = ctx.assemble(task, coded, &storage.records);
    Coded { nals, summary, storage }
}

/// A B picture: once its references are complete, coded as `Sequential` codes it.
pub(crate) fn code_b(ctx: &Context, task: &FrameTask, qp: u8, lists: &Lists, mut storage: Storage) -> Coded {
    for r in lists.0.iter().chain(&lists.1) {
        r.wait_complete();
    }
    let offsets = ctx.aq_offsets(&task.src);
    let guards = (read_all(&lists.0), read_all(&lists.1));
    let pics: (Vec<&RefPicture>, Vec<&RefPicture>) = (
        guards.0.iter().map(|g| &**g).collect(),
        guards.1.iter().map(|g| &**g).collect(),
    );
    let (recon, records) = (&mut storage.recon, &mut storage.records);
    let (nals, summary) = ctx.code(
        task,
        qp,
        offsets.as_deref(),
        (&pics.0, &pics.1),
        &mut Sequential,
        recon,
        records,
        &mut None,
    );
    Coded { nals, summary, storage }
}

fn read_all(list: &[Arc<SharedRef>]) -> Vec<RwLockReadGuard<'_, RefPicture>> {
    list.iter().map(|r| r.read()).collect()
}
