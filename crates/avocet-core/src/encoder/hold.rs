//! Frames whose kind is decided, held until the lookahead has seen what the frames after them
//! copy from them (`Params::lookahead`, `ratecontrol::propagation`).

use super::ancestry::Ancestry;
use super::core::{CoreEncoder, FrameKind};
use super::reorder::Waiting;
use super::task::FrameTask;
use crate::params::RateControl;
use crate::ratecontrol::model::crf_qp;
use crate::ratecontrol::propagation::{Node, Parent, expected_error, inherited, lowered, own_weight, share};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug)]
pub(super) struct Held {
    frame: Waiting,
    kind: FrameKind,
    /// The QP offsets that adaptive quantisation gives its macroblocks.
    masking: Vec<i8>,
    node: Node,
}

/// The nominal QP ABR streams are taken to have.
const ABR_QP: f64 = 25.0;

impl CoreEncoder {
    /// The squared error the stream is expected to have, for `propagation::share`. The rate
    /// controller's own QPs are no choice: with several pictures in flight they come later.
    fn stream_error(&self) -> f32 {
        expected_error(match self.ctx.params.rate {
            RateControl::Crf { crf, .. } => crf_qp(crf.hundredths(), true),
            RateControl::Abr { .. } | RateControl::Cqp { .. } => ABR_QP,
        })
    }

    /// Takes the next frame in coding order, predicted in the lookahead as `ancestry` says.
    pub(super) fn hold(&mut self, frame: Waiting, kind: FrameKind, ancestry: Ancestry) {
        let blocks = self.ctx.geo.mb_count();
        let masking = self.ctx.aq_offsets(&frame.src).unwrap_or_else(|| vec![0; blocks]);
        let error = self.stream_error();
        let parents = ancestry.sides.into_iter().map(|side| Parent {
            display: side.display,
            vectors: side.vectors,
            shares: (0..blocks)
                .map(|i| f32::from(side.halves[i]) / 2.0 * share(ancestry.intra[i], ancestry.inter[i], error))
                .collect(),
        });
        let node = Node {
            display: frame.display,
            across: self.ctx.geo.mb_width(),
            own: masking.iter().map(|&o| own_weight(o)).collect(),
            parents: parents.collect(),
        };
        self.reorder.held.push_back(Held {
            frame,
            kind,
            masking,
            node,
        });
    }

    /// Plans the held frames but for the last `keep`, in coding order.
    pub(super) fn release(&mut self, keep: usize, tasks: &mut Vec<FrameTask>) {
        while self.reorder.held.len() > keep {
            let first = self.reorder.held.front().expect("more than `keep`");
            // No picture is predicted from a B picture.
            let offsets = (first.kind != FrameKind::B).then(|| {
                let weights = inherited(self.reorder.held.iter().map(|h| &h.node));
                let blocks = first.masking.iter().zip(&first.node.own).zip(&weights);
                blocks.map(|((&m, &own), &w)| lowered(m, own, w)).collect()
            });
            let h = self.reorder.held.pop_front().expect("more than `keep`");
            tasks.push(self.plan_task(h.frame, h.kind, offsets.unwrap_or(h.masking)));
        }
    }
}
