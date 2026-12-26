//! The jobs of one picture (design 20). An I or P picture is two jobs, the analyser and the
//! finisher of its row pipeline (rows.rs). A B picture (never a reference here) is one: it
//! waits for its references to be complete and is coded as `Sequential` codes it.

use super::rows::{self, Handoff};
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::MbRecord;
use avocet_core::analysis::weights::weighted_copy;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{Context, FrameSummary, FrameTask, RowSyntax, Sequential};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::params::Geometry;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, RwLockReadGuard};

/// The storage a picture is constructed in.
#[derive(Debug)]
pub(crate) struct Storage {
    /// The picture as a decoder outputs it.
    pub recon: Picture,
    /// The analyser's unfiltered picture (I and P pictures).
    pub scratch: Picture,
    /// The rows' syntax buffers, one per macroblock row once a picture has used them
    /// (I and P pictures).
    pub rows: Vec<RowSyntax>,
    /// One record per macroblock.
    pub records: Vec<MbRecord>,
}

impl Storage {
    /// New storage around the output picture `recon` (on the thread that first needs it).
    pub fn new(geo: &Geometry, recon: Picture) -> Storage {
        Storage {
            recon,
            scratch: Picture::new(geo),
            rows: Vec::new(),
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
    /// Reference storage the picture no longer needs (what its shared picture held before).
    pub spare: Option<RefPicture>,
}

/// The references of a picture, by list.
pub(crate) type Lists = (Vec<Arc<SharedRef>>, Vec<Arc<SharedRef>>);

/// The analyser of an I or P picture: `task` at `qp` from RefPicList0 `l0`, its AQ offsets
/// and then its rows handed over `to`.
pub(crate) fn analyse(
    ctx: &Context,
    task: &FrameTask,
    qp: u8,
    l0: &[Arc<SharedRef>],
    (scratch, buffers): (Picture, Vec<RowSyntax>),
    to: &Sender<Handoff>,
) {
    let offsets = ctx.aq_offsets(&task.src);
    to.send(Handoff::Start {
        offsets: offsets.clone(),
    })
    .expect("the finisher");
    // A weighted picture's search reads RefPicList0[0] weighted: the copy waits for the
    // whole reference.
    let mut weighted = None;
    if !task.weights.is_none() {
        l0[0].wait_complete();
        weighted_copy(&l0[0].read(), &task.weights, &mut weighted);
    }
    let job = ctx.job(task, qp, offsets.as_deref(), &[], &[], weighted.as_ref());
    rows::analyse(&job, l0, scratch, buffers, to);
}

/// The finisher of an I or P picture: its rows from `from` coded, filtered and published
/// into `publisher` if the picture becomes a reference, then the access unit.
pub(crate) fn finish(
    ctx: &Context,
    task: &FrameTask,
    qp: u8,
    from: &Receiver<Handoff>,
    mut publisher: Option<Publisher>,
    storage: (Picture, Vec<MbRecord>),
) -> Coded {
    let Handoff::Start { offsets } = from.recv().expect("the analyser") else {
        panic!("rows before the start");
    };
    let job = ctx.job(task, qp, offsets.as_deref(), &[], &[], None);
    let (coded, storage) = rows::finish(&job, from, storage, publisher.as_mut());
    let spare = publisher.map(|p| {
        let col = (ctx.params().bframes > 0).then(|| storage.records.iter().map(MbRecord::corners));
        p.finish(&storage.recon, col.into_iter().flatten())
    });
    let (nals, summary) = ctx.assemble(task, coded, &storage.records);
    Coded {
        nals,
        summary,
        storage,
        spare,
    }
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
    Coded {
        nals,
        summary,
        storage,
        spare: None,
    }
}

fn read_all(list: &[Arc<SharedRef>]) -> Vec<RwLockReadGuard<'_, RefPicture>> {
    list.iter().map(|r| r.read()).collect()
}
