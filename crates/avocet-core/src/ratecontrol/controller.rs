//! The rate controller: a pure state machine. `plan` maps (frame type, cost estimates) to a
//! frame QP without changing anything; `commit` takes the bits the frame actually produced
//! and either accepts them (the only state transition) or, when a VBV would underflow, asks
//! for the frame again at a higher QP. No clock, no thread count and no I/O enters, so the
//! stream is a function of the parameters and the input (design 2.2).

use super::abr::Abr;
use super::math::{log2, qp_of, qscale, round};
use super::model::{complexity_qp, complexity_weight, crf_qp};
use super::predictor::Predictor;
use super::types::{FrameCost, FrameType, Verdict};
use super::vbv::Cpb;
use crate::params::{Aq, Params, RateControl};

/// Lowest QP a lossy frame or macroblock gets: QP 0 means lossless (spec 05 §1), WP8's path.
pub const MIN_LOSSY_QP: u8 = 1;
const MAX_QP: f64 = 51.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Cqp { qp: u8 },
    Crf { qp: f64 },
    Abr(Abr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RateController {
    mode: Mode,
    /// I frames are this much below P frames: 6 · log2(ipratio) (spec 05 §1).
    ip_offset: f64,
    /// B frames are this much above P frames: 6 · log2(pbratio) (spec 05 §1, §3).
    pb_offset: f64,
    qp_min: f64,
    qp_max: f64,
    qp_step: f64,
    aq_strength_x100: Option<u16>,
    predictors: [Predictor; 3],
    cpb: Option<Cpb>,
    /// The P-equivalent QP of the last committed frame.
    last_base: Option<f64>,
    vbv_violations: u32,
}

fn slot(ty: FrameType) -> usize {
    match ty {
        FrameType::I => 0,
        FrameType::P => 1,
        FrameType::B => 2,
    }
}

impl RateController {
    /// `params` must have passed `validate`.
    pub fn new(params: &Params) -> RateController {
        let rc = &params.rc;
        let (mode, adaptive) = match params.rate {
            // Lossless (CQP 0, CRF below 1; WP8): every frame at QP 0, coded with bypass.
            rate if rate.is_lossless() => (Mode::Cqp { qp: 0 }, false),
            RateControl::Cqp { qp } => (Mode::Cqp { qp }, false),
            RateControl::Crf { crf, .. } => (
                Mode::Crf {
                    qp: crf_qp(crf.hundredths()),
                },
                true,
            ),
            RateControl::Abr { kbps, .. } => (
                Mode::Abr(Abr::new(kbps, params.fps.num, params.fps.den, rc.ratetol_x100)),
                true,
            ),
        };
        let aq_strength_x100 = match rc.aq {
            Aq::Variance { strength_x100 } if adaptive => Some(strength_x100),
            _ => None,
        };
        RateController {
            mode,
            ip_offset: 6.0 * log2(f64::from(rc.ip_ratio_x100) / 100.0),
            pb_offset: 6.0 * log2(f64::from(rc.pb_ratio_x100) / 100.0),
            qp_min: f64::from(rc.qp_min.min(51)),
            qp_max: f64::from(rc.qp_max.min(51)),
            qp_step: f64::from(rc.qp_step),
            aq_strength_x100,
            predictors: [FrameType::I, FrameType::P, FrameType::B].map(Predictor::start),
            cpb: params.rate.vbv().map(|v| Cpb::new(v, rc.vbv_init, params.fps)),
            last_base: None,
            vbv_violations: 0,
        }
    }

    /// The AQ strength to apply to this stream's macroblocks, if any (CRF and ABR only).
    pub fn aq_strength_x100(&self) -> Option<u16> {
        self.aq_strength_x100
    }

    /// Access units that underflowed the CPB because even QP 51 was too many bits.
    pub fn vbv_violations(&self) -> u32 {
        self.vbv_violations
    }

    fn type_offset(&self, ty: FrameType) -> f64 {
        match ty {
            FrameType::I => self.ip_offset,
            FrameType::P => 0.0,
            FrameType::B => -self.pb_offset,
        }
    }

    /// The P-equivalent QP the mode asks for, before bounds.
    fn wanted_base(&self, ty: FrameType, cost: &FrameCost) -> f64 {
        match self.mode {
            Mode::Cqp { qp } => f64::from(qp),
            Mode::Crf { qp } => qp + complexity_qp(cost),
            Mode::Abr(abr) => {
                let c = self.predictors[slot(ty)].bits_at_unit_qscale(cost.for_type(ty));
                let w = complexity_weight(ty, cost) / qscale(4.0 + self.type_offset(ty));
                qp_of(abr.qscale(c, w)) + self.type_offset(ty)
            }
        }
    }

    /// Whether `plan` and `commit` read the frame costs: everywhere but CQP (which has no
    /// VBV), where the QP is fixed and the bit predictors serve nothing.
    pub fn reads_costs(&self) -> bool {
        !matches!(self.mode, Mode::Cqp { .. })
    }

    /// The frame QP for a frame of type `ty` with costs `cost`.
    pub fn plan(&self, ty: FrameType, cost: &FrameCost) -> u8 {
        if let Mode::Cqp { qp } = self.mode {
            let i_offset = round(self.ip_offset) as u8;
            let b_offset = round(self.pb_offset) as u8;
            return match ty {
                FrameType::I if qp > 0 => qp.saturating_sub(i_offset).max(MIN_LOSSY_QP),
                FrameType::B if qp > 0 => qp.saturating_add(b_offset).min(MAX_QP as u8),
                FrameType::I | FrameType::P | FrameType::B => qp,
            };
        }
        let mut base = self.wanted_base(ty, cost);
        if let Some(last) = self.last_base {
            base = base.clamp(last - self.qp_step, last + self.qp_step);
        }
        let mut qp = (base - self.type_offset(ty)).clamp(self.qp_min, self.qp_max);
        if let Some(cpb) = &self.cpb {
            // Keep half the initial fullness after this frame's period has refilled the buffer.
            let room = cpb.available_bits() as f64 + cpb.bits_per_frame() as f64 - cpb.initial_bits() as f64 / 2.0;
            let cap = room.min(cpb.available_bits() as f64).max(1.0);
            let c = self.predictors[slot(ty)].bits_at_unit_qscale(cost.for_type(ty));
            qp = qp.max(qp_of(c / cap));
        }
        round(qp).clamp(f64::from(MIN_LOSSY_QP), MAX_QP) as u8
    }

    /// The frame was coded at `qp` (its slice QP) and produced `bits` (the whole access unit).
    pub fn commit(&mut self, ty: FrameType, cost: &FrameCost, qp: u8, bits: u64) -> Verdict {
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
        let q = f64::from(qp);
        let offset = self.type_offset(ty);
        if let Mode::Abr(abr) = &mut self.mode {
            abr.commit(bits, qscale(q), complexity_weight(ty, cost) / qscale(4.0 + offset));
        }
        if self.reads_costs() {
            self.predictors[slot(ty)].update(cost.for_type(ty), q, bits);
        }
        if let Some(cpb) = &mut self.cpb
            && !cpb.commit(bits)
        {
            self.vbv_violations += 1;
        }
        self.last_base = Some(q + offset);
        Verdict::Accept
    }
}
