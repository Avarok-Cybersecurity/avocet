//! The deterministic float helpers of rate control against the platform's libm.

use avocet_core::ratecontrol::math::{exp2, floor, log2, qp_of, qscale, round};

#[test]
fn exp2_and_log2_match_libm() {
    let mut x = -60.0;
    while x < 60.0 {
        let (a, b) = (exp2(x), x.exp2());
        assert!(((a - b) / b).abs() < 1e-13, "exp2({x}) = {a}, libm {b}");
        x += 0.37;
    }
    for v in [1e-9, 0.001, 0.5, 1.0, 1.5, 2.0, 3.0, 1000.0, 123_456_789.0, 1e15] {
        let (a, b) = (log2(v), f64::log2(v));
        assert!((a - b).abs() < 1e-12, "log2({v}) = {a}, libm {b}");
    }
}

#[test]
fn floor_and_round() {
    for (x, f, r) in [
        (2.5, 2.0, 3.0),
        (-2.5, -3.0, -2.0),
        (-0.1, -1.0, 0.0),
        (7.0, 7.0, 7.0),
        (2.49, 2.0, 2.0),
    ] {
        assert_eq!((floor(x), round(x)), (f, r), "{x}");
    }
}

#[test]
fn qscale_doubles_every_six_qp() {
    assert!((qscale(4.0) - 1.0).abs() < 1e-15);
    for qp in 0..46 {
        let q = f64::from(qp);
        assert!((qscale(q + 6.0) / qscale(q) - 2.0).abs() < 1e-12);
        assert!((qp_of(qscale(q)) - q).abs() < 1e-9);
    }
}

#[test]
fn predictors_start_from_the_measured_coefficients() {
    use avocet_core::ratecontrol::FrameType;
    use avocet_core::ratecontrol::predictor::Predictor;
    // Record 10.4: bits · qscale / cost over the first frames of the four clips.
    let at = |ty| Predictor::start(ty).bits_at_unit_qscale(1000);
    assert_eq!(at(FrameType::I), 2900.0);
    assert_eq!(at(FrameType::P), 1300.0);
    let p = Predictor::start(FrameType::P);
    assert!((p.predict(1000, 4.0) - 1300.0).abs() < 1e-9, "qscale 1 at QP 4");
}

#[test]
fn abr_weights_a_frame_by_the_cost_of_its_type() {
    use avocet_core::ratecontrol::FrameType;
    use avocet_core::ratecontrol::model::{REF_INTER_PER_MB, REF_INTRA_PER_MB, complexity_weight};
    use avocet_core::ratecontrol::types::FrameCost;
    let frame = |intra: f64, inter: f64| FrameCost {
        intra: (intra * 100.0) as u64,
        inter: Some((inter * 100.0) as u64),
        histogram_change: Some(0),
        mbs: 100,
    };
    let typical = frame(REF_INTRA_PER_MB, REF_INTER_PER_MB);
    assert!((complexity_weight(FrameType::I, &typical) - 1.0).abs() < 1e-9);
    assert!((complexity_weight(FrameType::P, &typical) - 1.0).abs() < 1e-9);
    // A P frame that predicts 4x worse: 2 · 2.4 = 4.8 QP more, whatever its intra cost.
    let bad = frame(REF_INTRA_PER_MB, 4.0 * REF_INTER_PER_MB);
    assert!((complexity_weight(FrameType::P, &bad) - qscale(8.8)).abs() < 1e-6);
    assert!((complexity_weight(FrameType::I, &bad) - 1.0).abs() < 1e-9);
}
