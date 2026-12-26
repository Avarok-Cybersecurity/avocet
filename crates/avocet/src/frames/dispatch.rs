//! Putting a planned picture on the threads (design 20, 23.3 mode c).

use super::code::{Lists, Storage};
use super::shared::{Publisher, SharedRef};
use super::task::PictureTask;
use super::{Flying, Frames};
use avocet_core::encoder::{CoreEncoder, FrameTask};
use avocet_core::frame::RefPicture;
use std::sync::Arc;
use std::sync::mpsc::sync_channel;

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
            shared
        });
        let storage = self.spare.pop();
        let recon = storage.is_none().then(|| core.picture());
        let (tx, rx) = sync_channel(1);
        let ctx = Arc::clone(&self.ctx);
        let (job_task, col, spawner) = (task.clone(), self.ctx.params().bframes > 0, self.workers.spawner());
        // The first run builds what the spares could not give, on a worker.
        self.workers.spawn(move || {
            let publisher = publisher.map(|shared| Publisher::new(shared, col, *ctx.kernels()));
            let storage = storage.unwrap_or_else(|| Storage::new(&geo, recon.expect("output storage")));
            PictureTask::new(ctx, job_task, qp, lists, publisher, storage, tx, spawner).queue();
        });
        self.flying.push_back(Flying { task, qp, done: rx });
        self.retire(core);
    }

    fn ref_storage(&mut self) -> RefPicture {
        let geo = self.ctx.geometry();
        let (w, h) = (16 * geo.mb_width(), 16 * geo.mb_height());
        self.spare_refs.pop().unwrap_or_else(|| RefPicture::blank(w, h))
    }
}
