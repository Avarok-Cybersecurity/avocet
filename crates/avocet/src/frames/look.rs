//! The lookahead on the frame threads: each frame's job builds its half-resolution picture,
//! takes the previous frame's from the job before it (a channel, which closes if that job
//! fails) and computes its costs (`Context::cost`, what the sequential driver computes).

use crate::pool::workers::Workers;
use avocet_core::encoder::Context;
use avocet_core::input::SourceFrame;
use avocet_core::ratecontrol::{FrameCost, LowRes};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

/// The chain of lookahead jobs: where the next job takes the previous half-resolution
/// picture from.
#[derive(Debug, Default)]
pub(crate) struct Chain {
    prev: Option<Receiver<Arc<LowRes>>>,
}

impl Chain {
    /// Queues the costs of `src`, the frame after the last one queued; they arrive on the
    /// returned channel.
    pub(crate) fn queue(
        &mut self,
        workers: &Workers,
        ctx: &Arc<Context>,
        src: &Arc<SourceFrame>,
    ) -> Receiver<FrameCost> {
        let (cost_tx, cost_rx) = sync_channel(1);
        let (next_tx, next_rx): (SyncSender<Arc<LowRes>>, _) = sync_channel(1);
        let prev = self.prev.replace(next_rx);
        let (ctx, src) = (Arc::clone(ctx), Arc::clone(src));
        workers.spawn(move || {
            let _s = crate::waits::enter(crate::waits::State::Look);
            let lowres = Arc::new(ctx.lowres(&src));
            // The next job may not exist yet, or ever (the last frame): nothing waits then.
            let _ = next_tx.send(Arc::clone(&lowres));
            let prev = prev.map(|rx| {
                let _w = crate::waits::enter(crate::waits::State::LookPrev);
                rx.recv().expect("the previous frame's lookahead")
            });
            let cost = ctx.cost(&lowres, ctx.cost_prev(prev.as_deref()));
            let _ = cost_tx.send(cost);
        });
        cost_rx
    }
}
