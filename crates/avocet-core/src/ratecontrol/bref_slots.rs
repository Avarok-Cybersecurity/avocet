//! The middle reference B picture's bit predictor is its own (`slot`): a frame of either B
//! type updates its predictor only, with a VBV (bits applied at commit) and with ABR (bits
//! applied once due, `ABR_LAG` frames later).

use super::RateController;
use super::types::{FrameCost, FrameType};
use crate::params::{Crf, Fps, FrameSize, Params, Preset, RateControl, Vbv};

const COST: FrameCost = FrameCost {
    intra: 3_600_000,
    inter: Some(1_200_000),
    histogram_change: Some(30),
    mbs: 3600,
};

fn params(rate: RateControl) -> Params {
    let size = FrameSize {
        width: 1280,
        height: 720,
    };
    Params::from_preset(Preset::Ultrafast, size, Fps { num: 25, den: 1 }, rate)
}

/// Plans and commits frames 0..n as I then P, then frame n as `ty`, then P frames until
/// frame n's bits are applied; returns the predictors before and after they were.
fn around(rate: RateControl, ty: FrameType) -> ([super::predictor::Predictor; 4], [super::predictor::Predictor; 4]) {
    let mut rc = RateController::new(&params(rate));
    let lag = rc.lag().expect("bits are read");
    let n = 3 + lag;
    let mut seq = 0;
    let mut step = |rc: &mut RateController, t: FrameType| {
        let qp = rc.plan_frame(seq, t, &COST);
        let _ = rc.commit(seq, t, &COST, qp, 200_000 + 1000 * seq);
        seq += 1;
    };
    for k in 0..n {
        step(&mut rc, if k == 0 { FrameType::I } else { FrameType::P });
    }
    // With a VBV the commit applies the bits; with ABR the plan `lag` + 1 frames later does.
    let before = rc.predictors;
    step(&mut rc, ty);
    for _ in 0..lag {
        step(&mut rc, FrameType::P);
    }
    let applied_p = rc.predictors[1];
    let _ = rc.plan_frame(seq, FrameType::P, &COST);
    let mut after = rc.predictors;
    assert_eq!(after[1], applied_p, "only frame {n}'s bits apply at this plan");
    after[1] = before[1];
    (before, after)
}

#[test]
fn each_b_type_updates_its_own_predictor() {
    let vbv = RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: Some(Vbv {
            maxrate_kbps: 20_000,
            bufsize_kbit: 20_000,
        }),
    };
    let abr = RateControl::Abr { kbps: 4000, vbv: None };
    for rate in [vbv, abr] {
        for (ty, own, other) in [(FrameType::BRef, 3, 2), (FrameType::B, 2, 3)] {
            let (before, after) = around(rate, ty);
            assert_ne!(before[own], after[own], "{rate:?}: {ty:?} updates its predictor");
            assert_eq!(
                before[other], after[other],
                "{rate:?}: {ty:?} leaves the other B predictor"
            );
            assert_eq!(before[0], after[0], "{rate:?}: and the I predictor");
        }
    }
}
