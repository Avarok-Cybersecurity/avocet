//! The QP offsets of a picture's macroblocks from its slice's QP.

use super::context::Context;
use super::task::FrameTask;
use crate::analysis::aq;
use crate::input::SourceFrame;
use alloc::vec::Vec;

impl Context {
    /// The AQ offsets of `src`'s macroblocks, where the rate mode applies AQ.
    pub fn aq_offsets(&self, src: &SourceFrame) -> Option<Vec<i8>> {
        self.aq_strength_x100
            .map(|s| aq::offsets(&src.summary().luma, &self.geo, s))
    }

    /// The QP offsets of `task`'s macroblocks from its slice's.
    pub fn qp_offsets(&self, task: &FrameTask) -> Option<Vec<i8>> {
        if task.offsets.is_empty() {
            self.aq_offsets(&task.src)
        } else {
            Some(task.offsets.clone())
        }
    }
}
