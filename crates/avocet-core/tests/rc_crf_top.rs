//! The top of the CRF scale reaches the top of the QP range: CRF 51 codes P frames at QP 51
//! whatever their complexity, as x264 does, so the lowest bitrates are reachable. Below the
//! ramp (`model::CRF_RAMP_FROM`) the frame QPs are those of the plain model.

mod synth;

use avocet_core::params::{Crf, RateControl};
use avocet_core::ratecontrol::model::{CRF_RAMP_FROM, REF_INTRA_PER_MB, complexity_qp, crf_qp};
use avocet_core::ratecontrol::{FrameCost, FrameType, RateController};
use synth::{MBS, params};

fn cost(per_mb: u64) -> FrameCost {
    FrameCost {
        intra: per_mb * u64::from(MBS),
        inter: Some(per_mb * u64::from(MBS) / 3),
        histogram_change: Some(30),
        mbs: MBS,
    }
}

fn plan(h: i16, per_mb: u64, ty: FrameType) -> u8 {
    let rc = RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv: None,
    };
    RateController::new(&params(rc, 25)).plan(ty, &cost(per_mb))
}

const REF: u64 = REF_INTRA_PER_MB as u64;

#[test]
fn crf_51_codes_p_frames_at_qp_51() {
    for per_mb in [REF / 64, REF / 4, REF, 4 * REF] {
        assert_eq!(plan(5100, per_mb, FrameType::P), 51, "{per_mb} per macroblock");
        assert_eq!(plan(5100, per_mb, FrameType::B), 51);
    }
}

#[test]
fn below_the_ramp_the_model_is_unchanged() {
    for per_mb in [REF / 64, REF / 4, REF, 4 * REF] {
        let h = 100 * CRF_RAMP_FROM as i16;
        let model = (crf_qp(h, false) + complexity_qp(&cost(per_mb))).round() as u8;
        assert_eq!(plan(h, per_mb, FrameType::P), model, "{per_mb} per macroblock");
    }
}

#[test]
fn qp_rises_with_crf_through_the_ramp() {
    for per_mb in [REF / 64, REF, 4 * REF] {
        let qps: Vec<u8> = (4000..=5100)
            .step_by(50)
            .map(|h| plan(h, per_mb, FrameType::P))
            .collect();
        assert!(qps.windows(2).all(|w| w[0] <= w[1]), "{per_mb}: {qps:?}");
    }
}
