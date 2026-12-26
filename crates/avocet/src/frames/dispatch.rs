//! Putting a planned picture on the threads (design 20).

use super::code::{self, Lists, Storage};
use super::shared::{Publisher, SharedRef};
use super::{Flying, Frames};
use avocet_core::analysis::MbRecord;
use avocet_core::encoder::{CoreEncoder, FrameTask};
use avocet_core::frame::{Picture, RefPicture};
use std::sync::Arc;
use std::sync::mpsc::{channel, sync_channel};

impl Frames {
    /// Plans `task`'s QP and puts it on a thread.
    pub(super) fn dispatch(&mut self, core: &mut CoreEncoder, task: FrameTask) {
        let qp = core.plan(&task);
        let find = |m: &avocet_core::frame::RefMeta| {
            let r = self
                .refs
                .iter()
                .find(|r| r.meta.id == m.id)
                .expect("a listed reference is planned");
            Arc::clone(r)
        };
        let lists: Lists = (task.l0.iter().map(find).collect(), task.l1.iter().map(find).collect());
        let geo = *self.ctx.geometry();
        // Storage the spares cannot give is built on the workers, not here (design 23b step
        // 3): only the shared reference's (zeroed, untouched) and the output picture's.
        let publisher = task.becomes.map(|meta| {
            let shared = SharedRef::new(meta, self.ref_storage(), geo.mb_height());
            self.refs.push(Arc::clone(&shared));
            (shared, self.spare_refs.pop())
        });
        let storage = self.spare.pop();
        let recon = storage.is_none().then(|| core.picture());
        let (tx, rx) = sync_channel(1);
        let ctx = Arc::clone(&self.ctx);
        if task.l1.is_empty() {
            let parts = storage.map(|s| (s.scratch, s.rows, s.recon, s.records));
            let (mine, theirs) = match parts {
                Some((scratch, rows, recon, records)) => (Some((scratch, rows)), Some((recon, records))),
                None => (None, None),
            };
            let (rows_tx, rows_rx) = channel();
            let (a_ctx, a_task) = (Arc::clone(&ctx), task.clone());
            // The analyser first: the finisher waits for it (workers.rs).
            self.workers.spawn(move || {
                let _s = crate::waits::enter(crate::waits::State::Analyse);
                let own = mine.unwrap_or_else(|| (Picture::new(&geo), Vec::new()));
                code::analyse(&a_ctx, &a_task, qp, &lists.0, own, &rows_tx);
            });
            let job_task = task.clone();
            self.workers.spawn(move || {
                let _s = crate::waits::enter(crate::waits::State::Finish);
                let (w, h) = (16 * geo.mb_width(), 16 * geo.mb_height());
                let publisher = publisher
                    .map(|(shared, local)| Publisher::new(shared, local.unwrap_or_else(|| RefPicture::blank(w, h))));
                let own =
                    theirs.unwrap_or_else(|| (recon.expect("output storage"), vec![MbRecord::BLANK; geo.mb_count()]));
                let coded = code::finish(&ctx, &job_task, qp, &rows_rx, publisher, own);
                let _ = tx.send(coded);
            });
        } else {
            assert!(publisher.is_none(), "B pictures are not references");
            // Queued once its later reference is complete, so that it does not hold a
            // thread while it waits (it still waits for every reference, the earlier one
            // included; nothing waits for it but this thread).
            let (job_task, spawner) = (task.clone(), self.workers.spawner());
            let later = Arc::clone(lists.1.first().expect("a B picture has RefPicList1"));
            later.when_complete(move || {
                spawner.spawn(move || {
                    let _s = crate::waits::enter(crate::waits::State::CodeB);
                    let storage = storage.unwrap_or_else(|| Storage::new(&geo, recon.expect("output storage")));
                    let _ = tx.send(code::code_b(&ctx, &job_task, qp, &lists, storage));
                });
            });
        }
        self.flying.push_back(Flying { task, qp, done: rx });
        self.retire(core);
    }

    fn ref_storage(&mut self) -> RefPicture {
        let geo = self.ctx.geometry();
        let (w, h) = (16 * geo.mb_width(), 16 * geo.mb_height());
        self.spare_refs.pop().unwrap_or_else(|| RefPicture::blank(w, h))
    }
}
