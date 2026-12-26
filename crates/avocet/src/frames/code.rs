//! The job of one picture (design 23.3 mode c): its row chain (rows.rs), whatever its type.

use super::rows;
use super::shared::{Publisher, SharedRef};
use avocet_core::analysis::MbRecord;
use avocet_core::analysis::weights::weighted_copy;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{Context, FrameSummary, FrameTask};
use avocet_core::frame::Picture;
use avocet_core::params::Geometry;
use std::sync::Arc;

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

/// A picture: `task` at `qp` from its references `lists`, its rows coded, deblocked and
/// published into `publisher` if the picture becomes a reference, then the access unit.
pub(crate) fn code(
    ctx: &Context,
    task: &FrameTask,
    qp: u8,
    lists: &Lists,
    mut publisher: Option<Publisher>,
    mut storage: Storage,
) -> Coded {
    let offsets = ctx.aq_offsets(&task.src);
    // A weighted picture's search reads RefPicList0[0] weighted: the copy waits for the
    // whole reference.
    let mut weighted = None;
    if !task.weights.is_none() {
        lists.0[0].wait_complete();
        weighted_copy(&lists.0[0].read(), &task.weights, &mut weighted);
    }
    let job = ctx.job(task, qp, offsets.as_deref(), &[], &[], weighted.as_ref());
    let coded = rows::code(
        &job,
        lists,
        &mut storage.recon,
        &mut storage.records,
        publisher.as_mut(),
    );
    if let Some(p) = publisher {
        p.finish(&storage.recon, &storage.records);
    }
    let (nals, summary) = ctx.assemble(task, coded, &storage.records);
    Coded { nals, summary, storage }
}
