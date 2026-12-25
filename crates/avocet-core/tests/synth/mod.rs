//! A synthetic encoder for the rate-control tests: frames are cost estimates, and a frame
//! coded at QP q produces k · cost / qscale(q)^beta bits, a power law with the shape of
//! avocet's measured I frames (record 10.4) but a different exponent and scale, so the
//! controller is tested on a model it was not tuned to. Mocking the encoder is justified:
//! the controller's contract is exactly (type, cost, bits) → QP; the real encoder is run
//! against it in avocet-harness's rc tests.

#![allow(dead_code)]

pub mod hrd;

use avocet_core::params::{Fps, FrameSize, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, FrameType, RateController, Verdict};

pub const MBS: u32 = 3600; // 1280x720

pub struct Model {
    pub k: f64,
    pub beta: f64,
}

/// Exponent below 1, like intra frames; the scale is arbitrary.
pub const MODEL: Model = Model { k: 2.5, beta: 0.85 };

impl Model {
    pub fn bits(&self, cost: u64, qp: u8) -> u64 {
        let qscale = 2f64.powf((f64::from(qp) - 4.0) / 6.0);
        (self.k * cost as f64 / qscale.powf(self.beta)).max(1.0) as u64
    }
}

/// A deterministic pseudo-random sequence in [0, 1).
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `n` frames whose intra cost per MB wanders over 300..1500 (smooth drift plus noise) and
/// whose inter cost is a quarter to a half of it.
pub fn content(n: usize, seed: u64) -> Vec<FrameCost> {
    let mut r = Lcg(seed);
    (0..n)
        .map(|i| {
            let drift = 900.0 + 600.0 * ((i as f64) / 40.0).sin();
            let per_mb = drift * (0.9 + 0.2 * r.next());
            let intra = (per_mb * f64::from(MBS)) as u64;
            FrameCost {
                intra,
                inter: (i > 0).then(|| (intra as f64 * (0.25 + 0.25 * r.next())) as u64),
                histogram_change: (i > 0).then_some(30),
                mbs: MBS,
            }
        })
        .collect()
}

pub fn params(rate: RateControl, fps: u32) -> Params {
    Params::from_preset(
        Preset::Ultrafast,
        FrameSize {
            width: 1280,
            height: 720,
        },
        Fps { num: fps, den: 1 },
        rate,
    )
}

/// Runs the controller over the frames (types from `ty`), coding each with `model` and
/// honouring retries, each frame committed before the next is planned; returns (QP, bits)
/// per frame.
pub fn run(
    rc: &mut RateController,
    frames: &[FrameCost],
    ty: impl Fn(usize) -> FrameType,
    model: &Model,
) -> Vec<(u8, u64)> {
    frames
        .iter()
        .enumerate()
        .map(|(i, cost)| {
            let (t, seq) = (ty(i), i as u64);
            let mut qp = rc.plan_frame(seq, t, cost);
            loop {
                let bits = model.bits(cost.for_type(t), qp);
                match rc.commit(seq, t, cost, qp, bits) {
                    Verdict::Accept => break (qp, bits),
                    Verdict::Retry { qp: again } => {
                        assert!(again > qp, "a retry raises the QP");
                        qp = again;
                    }
                }
            }
        })
        .collect()
}

pub fn i_only(_: usize) -> FrameType {
    FrameType::I
}

/// An IDR every 30 frames, P frames between.
pub fn gop30(i: usize) -> FrameType {
    if i.is_multiple_of(30) {
        FrameType::I
    } else {
        FrameType::P
    }
}

pub fn kbps(out: &[(u8, u64)], fps: u32) -> f64 {
    out.iter().map(|&(_, b)| b as f64).sum::<f64>() * f64::from(fps) / out.len() as f64 / 1000.0
}
