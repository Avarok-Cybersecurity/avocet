//! Frames in flight (design 20, decision D2). A driver may code several frames at once, so a
//! frame's QP cannot wait for the bits of the frame just before it. Each rate mode therefore
//! has a fixed lag: frame n is planned from the bits of frames up to n - 1 - lag, whatever
//! the number of threads. Commits that arrive earlier are held and applied exactly when they
//! fall due, so a driver that commits every frame at once (one thread) and one that commits
//! late plan the same QPs.
//!
//! - CQP, and CRF without a VBV, read no bits at all: no lag, any frame may be planned.
//! - A VBV must see every earlier frame's size before it plans or accepts one (and it may ask
//!   for a frame again): lag 0, frames are planned one after another.
//! - ABR without a VBV: `ABR_LAG`. The frames planned but not yet applied count with the
//!   bits their own predictor gives them at their planned QP, so the controller does not
//!   correct the same error again for every frame in flight.

use super::abr::Abr;
use super::controller::{MAX_QP, Mode, RateController, slot};
use super::math::{log2, qscale, round};
use super::model::complexity_weight;
use super::types::{FrameCost, FrameType, Verdict};

/// Frames of ABR's lag: frame n's QP sees the bits of frames up to n - 1 - `ABR_LAG`. It also
/// bounds the frames an ABR stream can have in flight (`ABR_LAG + 1`). Chosen with the
/// synthetic and clip ABR accuracy checks (rc tests, design 20).
pub const ABR_LAG: u64 = 8;

/// A committed frame whose bits are not yet due.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pending {
    pub seq: u64,
    pub bits: u64,
    pub qp: u8,
}

/// A planned frame whose bits are not yet applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Planned {
    pub seq: u64,
    pub ty: FrameType,
    pub cost: FrameCost,
    pub qp: u8,
}

impl RateController {
    /// The frames between a frame and the last one whose bits its QP may depend on: `None`
    /// when no QP depends on bits.
    pub fn lag(&self) -> Option<u64> {
        match self.mode {
            _ if self.cpb.is_some() => Some(0),
            Mode::Abr(_) => Some(ABR_LAG),
            Mode::Cqp { .. } | Mode::Crf { .. } => None,
        }
    }

    /// Whether frame `seq` (in coding order) can be planned: every commit due for it arrived.
    pub fn can_plan(&self, seq: u64) -> bool {
        self.lag().is_none_or(|l| self.received >= seq.saturating_sub(l))
    }

    /// The QP of frame `seq` (coding order; frames are planned in order), from the commits
    /// of frames up to seq - 1 - lag only.
    ///
    /// # Panics
    /// If a due commit has not arrived (`can_plan` is false).
    pub fn plan_frame(&mut self, seq: u64, ty: FrameType, cost: &FrameCost) -> u8 {
        assert!(self.can_plan(seq), "frame {seq} planned before a due commit arrived");
        let lag = self.lag();
        while let Some(p) = self.pending.front().copied() {
            if lag.is_some_and(|l| p.seq + l >= seq) {
                break;
            }
            self.pending.pop_front();
            let f = self.planned.pop_front().expect("a committed frame was planned");
            assert_eq!(f.seq, p.seq, "commits apply in coding order");
            self.apply(f.ty, &f.cost, p.qp, p.bits);
        }
        let qp = self.plan(ty, cost);
        if self.cpb.is_none() {
            self.last_base = Some(f64::from(qp) + self.type_offset(ty));
        }
        self.planned.push_back(Planned {
            seq,
            ty,
            cost: *cost,
            qp,
        });
        qp
    }

    /// Frame `seq` (coding order; commits come in order) was coded at `qp` (its slice QP)
    /// and produced `bits` (the whole access unit). With a VBV the bits are applied at once
    /// and may be refused (`Retry`); otherwise they are held until due and always accepted.
    pub fn commit(&mut self, seq: u64, ty: FrameType, cost: &FrameCost, qp: u8, bits: u64) -> Verdict {
        assert_eq!(seq, self.received, "frames commit in coding order");
        if let Some(cpb) = &self.cpb {
            let avail = cpb.available_bits().max(1);
            if bits > avail && qp < MAX_QP as u8 {
                let over = bits as f64 / avail as f64;
                let step = (6.0 * log2(over * 1.05)).max(1.0);
                return Verdict::Retry {
                    qp: (f64::from(qp) + round(step)).min(MAX_QP) as u8,
                };
            }
        }
        self.received += 1;
        if self.lag() == Some(0) {
            let f = self.planned.pop_front();
            assert!(f.is_none_or(|f| f.seq == seq), "commits apply in coding order");
            self.apply(ty, cost, qp, bits);
        } else {
            self.pending.push_back(Pending { seq, bits, qp });
        }
        Verdict::Accept
    }

    /// Adds an accepted frame's bits to the state.
    fn apply(&mut self, ty: FrameType, cost: &FrameCost, qp: u8, bits: u64) {
        let q = f64::from(qp);
        let offset = self.type_offset(ty);
        if let Mode::Abr(abr) = &mut self.mode {
            abr.commit(bits, qscale(q), complexity_weight(ty, cost) / qscale(4.0 + offset));
        }
        if self.predicts_bits() {
            self.predictors[slot(ty)].update(cost.for_type(ty), q, bits);
        }
        if let Some(cpb) = &mut self.cpb {
            if !cpb.commit(bits) {
                self.vbv_violations += 1;
            }
            self.last_base = Some(q + offset);
        }
    }

    /// ABR's state with the frames planned but not applied counted at their predicted bits.
    pub(super) fn abr_estimate(&self) -> Abr {
        let Mode::Abr(mut abr) = self.mode else {
            unreachable!("ABR mode")
        };
        for f in &self.planned {
            let q = f64::from(f.qp);
            let bits = self.predictors[slot(f.ty)].predict(f.cost.for_type(f.ty), q);
            let w = complexity_weight(f.ty, &f.cost) / qscale(4.0 + self.type_offset(f.ty));
            abr.commit(bits.max(1.0) as u64, qscale(q), w);
        }
        abr
    }
}
