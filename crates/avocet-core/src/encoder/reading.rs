//! What planning reads off the source frames alone. None of it depends on a decision, so a
//! driver may compute it on any thread (`Context::reading`, `Estimates`), as long as planning
//! gets it in input order: only the decisions themselves run in `CoreEncoder::admit`.

use super::context::Context;
use super::schedule::Sequential;
use crate::analysis::scroll::RowHashes;
use crate::input::SourceFrame;
use crate::ratecontrol::pairs::{Field, Look};
use crate::ratecontrol::{FrameCost, LowRes};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// A frame as planning sees it, each part where the parameters ask for it.
#[derive(Debug)]
pub struct Reading {
    pub(super) cost: FrameCost,
    /// Its rows, where the stream searches for scrolls.
    pub(super) rows: Option<RowHashes>,
    /// Its half-resolution picture, where the B pictures are chosen by content.
    pub(super) look: Option<Arc<Look>>,
    /// The QP offsets adaptive quantisation gives its macroblocks, where the lookahead lowers
    /// them.
    pub(super) masking: Option<Vec<i8>>,
}

impl Context {
    /// Reads `src`, whose lookahead costs are `cost`; `low` is its half-resolution picture if
    /// the costs were computed from one.
    pub fn reading(&self, src: &SourceFrame, low: Option<Arc<LowRes>>, cost: FrameCost) -> Reading {
        let p = &self.params;
        let look = || Look::new(low.unwrap_or_else(|| Arc::new(self.lowres(src))), self.kernels());
        // A fixed pattern of B pictures only needs the distance.
        let rows = |luma| match p.chooses_bframes() {
            true => RowHashes::of(luma),
            false => RowHashes::sample_of(luma),
        };
        Reading {
            cost,
            rows: p.scroll.then(|| rows(&src.picture().y)),
            look: p.chooses_bframes().then(|| Arc::new(look())),
            masking: p.propagates().then(|| self.aq_offsets(src)).flatten(),
        }
    }
}

/// How one frame is predicted from another, still to be computed.
pub type Estimate = Box<dyn FnOnce() -> Field + Send>;

/// Where the estimates that planning needs at once run: none waits for another.
pub trait Estimates {
    /// The results of `jobs`, in their order.
    fn all(&mut self, jobs: Vec<Estimate>) -> Vec<Field>;
}

impl Estimates for Sequential {
    fn all(&mut self, jobs: Vec<Estimate>) -> Vec<Field> {
        jobs.into_iter().map(|job| job()).collect()
    }
}
