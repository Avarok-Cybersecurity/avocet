//! Bits-per-frame predictor: bits ≈ coeff · cost / qscale, with `coeff` an exponentially
//! weighted average of what the coded frames of one type measured. The starting `coeff`
//! is avocet's measured value for the type (record 10.4); it only matters until the first
//! frame of the type has been coded.

use super::math::qscale;
use super::types::FrameType;

/// bits · qscale / intra cost measured on avocet's I frames: the geometric mean over the
/// first three frames of the four spec-07 clips at QP 18, 23, 28, 33 and 40 (range
/// 1.9–4.0; record 10.4).
pub const START_COEFF_I: f64 = 2.9;

/// bits · qscale / inter cost measured on avocet's P frames: the geometric mean over
/// frames 1–3 of the same clips and QPs, without frames whose inter cost is 0 (range
/// 0.15–4.7; record 10.4).
pub const START_COEFF_P: f64 = 1.3;

/// Weight of the past against one new frame.
const DECAY: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Predictor {
    coeff: f64,
    weight: f64,
}

impl Predictor {
    /// A predictor for frames of type `ty` that has seen no frame yet.
    pub fn start(ty: FrameType) -> Predictor {
        let coeff = match ty {
            FrameType::I => START_COEFF_I,
            // B frames start from the P value: both predict from inter costs, and the start
            // only matters until the first B frame is coded.
            FrameType::P | FrameType::B | FrameType::BRef => START_COEFF_P,
        };
        Predictor { coeff, weight: 0.25 }
    }

    /// The product coeff · cost, i.e. the predicted bits at qscale 1.
    pub fn bits_at_unit_qscale(&self, cost: u64) -> f64 {
        self.coeff * cost.max(1) as f64
    }

    pub fn predict(&self, cost: u64, qp: f64) -> f64 {
        self.bits_at_unit_qscale(cost) / qscale(qp)
    }

    pub fn update(&mut self, cost: u64, qp: f64, bits: u64) {
        let seen = bits as f64 * qscale(qp) / cost.max(1) as f64;
        let w = self.weight * DECAY;
        self.coeff = (self.coeff * w + seen) / (w + 1.0);
        self.weight = w + 1.0;
    }
}
