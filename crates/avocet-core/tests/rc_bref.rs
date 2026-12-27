//! The middle reference B picture's QP (`FrameType::BRef`): between P's and B's for the same
//! cost, at the default pbratio and others; all three equal at pbratio 1.0; CQP 0 stays 0.

mod synth;

use avocet_core::params::{Crf, RateControl};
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

fn qps(rate: RateControl, pb_ratio_x100: u16, c: &FrameCost) -> [u8; 3] {
    let mut p = params(rate, 25);
    p.rc.pb_ratio_x100 = pb_ratio_x100;
    let rc = RateController::new(&p);
    [FrameType::P, FrameType::BRef, FrameType::B].map(|t| rc.plan(t, c))
}

#[test]
fn bref_qp_lies_between_p_and_b() {
    let crf = RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: None,
    };
    for rate in [RateControl::Cqp { qp: 26 }, crf] {
        for per_mb in [300, 900, 3000] {
            let c = cost(per_mb);
            let default = params(rate, 25).rc.pb_ratio_x100;
            for ratio in [default, 130, 200] {
                let [p, bref, b] = qps(rate, ratio, &c);
                assert!(
                    p < bref && bref < b,
                    "{rate:?} pbratio {ratio}: P {p}, BRef {bref}, B {b}"
                );
            }
            let [p, bref, b] = qps(rate, 100, &c);
            assert!(
                p == bref && bref == b,
                "{rate:?} pbratio 1.0: P {p}, BRef {bref}, B {b}"
            );
        }
    }
    // CQP 26 at pbratio 1.60: B is 4 above P (6 log2 1.6 = 4.07), BRef half that.
    assert_eq!(qps(RateControl::Cqp { qp: 26 }, 160, &cost(900)), [26, 28, 30]);
    assert_eq!(qps(RateControl::Cqp { qp: 0 }, 160, &cost(900)), [0, 0, 0], "lossless");
}

/// The experimental share: 1.0 plans the middle picture as a B picture, 0.0 as a P picture;
/// above 1.0 is refused.
#[test]
fn bref_share_moves_it_between_p_and_b() {
    let c = cost(900);
    for (share, want) in [(100, 30), (0, 26), (50, 28)] {
        let mut p = params(RateControl::Cqp { qp: 26 }, 25);
        (p.rc.pb_ratio_x100, p.b_ref_share_x100) = (160, share);
        assert_eq!(RateController::new(&p).plan(FrameType::BRef, &c), want, "share {share}");
    }
    let mut p = params(RateControl::Cqp { qp: 26 }, 25);
    p.b_ref_share_x100 = 101;
    assert!(p.validate().is_err(), "a share above 1 is refused");
}
