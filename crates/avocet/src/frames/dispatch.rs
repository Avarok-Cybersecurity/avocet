//! Putting a planned picture on the threads (design 20).

use super::code::{self, Lists, Storage};
use super::shared::{Publisher, SharedRef};
use super::{Flying, Frames};
use avocet_core::encoder::{CoreEncoder, FrameTask, blank_decision};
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
        let mb_rows = self.ctx.geometry().mb_height();
        let publisher = task.becomes.map(|meta| {
            let shared = SharedRef::new(meta, self.ref_storage(), mb_rows);
            self.refs.push(Arc::clone(&shared));
            Publisher::new(shared, self.ref_storage())
        });
        let storage = self.spare.pop().unwrap_or_else(|| self.new_storage(core));
        let (tx, rx) = sync_channel(1);
        let ctx = Arc::clone(&self.ctx);
        if task.l1.is_empty() {
            let Storage {
                recon,
                scratch,
                analysed,
                settled,
            } = storage;
            let (rows_tx, rows_rx) = channel();
            let (a_ctx, a_task) = (Arc::clone(&ctx), task.clone());
            // The analyser first: the finisher waits for it (workers.rs).
            self.workers.spawn(move || {
                code::analyse(&a_ctx, &a_task, qp, &lists.0, (scratch, analysed), &rows_tx);
            });
            let job_task = task.clone();
            self.workers.spawn(move || {
                let coded = code::finish(&ctx, &job_task, qp, &rows_rx, publisher, (recon, settled));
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
                    let _ = tx.send(code::code_b(&ctx, &job_task, qp, &lists, storage));
                });
            });
        }
        self.flying.push_back(Flying { task, qp, done: rx });
        self.retire(core);
    }

    fn ref_storage(&mut self) -> RefPicture {
        self.spare_refs
            .pop()
            .unwrap_or_else(|| RefPicture::new(&Picture::new(self.ctx.geometry()), 0, 0))
    }

    fn new_storage(&self, core: &mut CoreEncoder) -> Storage {
        let n = self.ctx.geometry().mb_count();
        Storage {
            recon: core.picture(),
            scratch: Picture::new(self.ctx.geometry()),
            analysed: vec![blank_decision(); n],
            settled: vec![blank_decision(); n],
        }
    }
}
