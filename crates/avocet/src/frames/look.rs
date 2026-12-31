//! The lookahead on the frame threads: each frame's job builds its half-resolution picture,
//! takes the previous frame's from the job before it (a channel, which closes if that job
//! fails) and computes its costs (`Context::cost`) and what else planning reads of the frame
//! (`Context::reading`), as the sequential driver does; and planning's estimates, side by side.

use crate::pool::workers::Workers;
use avocet_core::encoder::{Context, Estimate, Estimates, Reading};
use avocet_core::input::SourceFrame;
use avocet_core::ratecontrol::LowRes;
use avocet_core::ratecontrol::pairs::Field;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

/// The chain of lookahead jobs: where the next job takes the previous half-resolution
/// picture from.
#[derive(Debug, Default)]
pub(crate) struct Chain {
    prev: Option<Receiver<Arc<LowRes>>>,
}

impl Chain {
    /// Queues the reading of `src`, the frame after the last one queued; it arrives on the
    /// returned channel.
    pub(crate) fn queue(&mut self, workers: &Workers, ctx: &Arc<Context>, src: &Arc<SourceFrame>) -> Receiver<Reading> {
        let (read_tx, read_rx) = sync_channel(1);
        let (next_tx, next_rx): (SyncSender<Arc<LowRes>>, _) = sync_channel(1);
        let prev = self.prev.replace(next_rx);
        let (ctx, src) = (Arc::clone(ctx), Arc::clone(src));
        workers.spawn(move || {
            let lowres = Arc::new(ctx.lowres(&src));
            // The next job may not exist yet, or ever (the last frame): nothing waits then.
            let _ = next_tx.send(Arc::clone(&lowres));
            let prev = prev.map(|rx| rx.recv().expect("the previous frame's lookahead"));
            let cost = ctx.cost(&lowres, ctx.cost_prev(prev.as_deref()));
            let _ = read_tx.send(ctx.reading(&src, Some(lowres), cost));
        });
        read_rx
    }
}

/// Planning's estimates on the threads, while the caller waits for them.
impl Estimates for &Workers {
    fn all(&mut self, jobs: Vec<Estimate>) -> Vec<Field> {
        let queue = |job: Estimate| {
            let (tx, rx) = sync_channel(1);
            self.spawn(move || {
                let _ = tx.send(job());
            });
            rx
        };
        let found: Vec<Receiver<Field>> = jobs.into_iter().map(queue).collect();
        let take = |rx: Receiver<Field>| rx.recv().expect("an estimate's thread failed");
        found.into_iter().map(take).collect()
    }
}
