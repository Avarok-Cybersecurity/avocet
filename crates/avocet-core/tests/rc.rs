//! Rate control on a synthetic encoder (common/mod.rs): CQP offsets, the CRF scale, ABR
//! accuracy, qpmin/qpmax/qpstep and ratetol (proof 4.4, COMPAT C23–C26, Q28–Q31).

mod synth;

use avocet_core::params::{Crf, RateControl};
use avocet_core::ratecontrol::{FrameCost, FrameType, RateController};
use synth::{MBS, MODEL, content, gop30, i_only, kbps, params, run};

fn crf(h: i16) -> RateControl {
    RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv: None,
    }
}

fn cost(per_mb: u64) -> FrameCost {
    FrameCost {
        intra: per_mb * u64::from(MBS),
        inter: Some(per_mb * u64::from(MBS) / 3),
        histogram_change: Some(30),
        mbs: MBS,
    }
}

#[test]
fn ipratio_offset() {
    // COMPAT Q29: CQP N codes P at N and I at N - round(6 log2 ipratio): 1.40 gives 3.
    let c = cost(900);
    for (ratio, i_qp) in [(140, 23), (110, 25), (100, 26), (200, 20)] {
        let mut p = params(RateControl::Cqp { qp: 26 }, 25);
        p.rc.ip_ratio_x100 = ratio;
        let rc = RateController::new(&p);
        assert_eq!(rc.plan(FrameType::I, &c), i_qp, "ipratio {ratio}");
        assert_eq!(rc.plan(FrameType::P, &c), 26);
        assert_eq!(rc.aq_strength_x100(), None, "CQP is constant QP: no AQ");
    }
    // An I frame never goes below QP 1 (QP 0 is lossless, WP8's path).
    let rc = RateController::new(&params(RateControl::Cqp { qp: 2 }, 25));
    assert_eq!(rc.plan(FrameType::I, &c), 1);
}

#[test]
fn pbratio_offset() {
    // CQP N codes B at N + round(6 log2 pbratio): 1.30 gives 2 (spec 05 §1); with CRF a B
    // frame is planned that much coarser than a P frame of the same cost.
    let c = cost(900);
    for (ratio, b_qp) in [(130, 28), (100, 26), (160, 30), (200, 32)] {
        let mut p = params(RateControl::Cqp { qp: 26 }, 25);
        p.rc.pb_ratio_x100 = ratio;
        assert_eq!(RateController::new(&p).plan(FrameType::B, &c), b_qp, "pbratio {ratio}");
    }
    let rc = RateController::new(&params(RateControl::Cqp { qp: 50 }, 25));
    assert_eq!(rc.plan(FrameType::B, &c), 51, "never above 51");
    let mut p = params(crf(2300), 25);
    p.rc.pb_ratio_x100 = 130;
    let rc = RateController::new(&p);
    let (p_qp, b_qp) = (rc.plan(FrameType::P, &c), rc.plan(FrameType::B, &c));
    assert!((2..=3).contains(&(b_qp - p_qp)), "CRF: P {p_qp}, B {b_qp}");
}

#[test]
fn crf_scale_on_the_model() {
    // Monotone in CRF; at the reference complexity CRF 23 is QP 22 for P and 19 for I
    // (record 10.4; spec 05 §3: ultrafast CRF 23 codes the IDR 3-5 QP below P).
    let at = |h, per_mb, ty| RateController::new(&params(crf(h), 25)).plan(ty, &cost(per_mb));
    let reference = avocet_core::ratecontrol::model::REF_INTRA_PER_MB as u64;
    assert_eq!(at(2300, reference, FrameType::P), 22);
    assert_eq!(at(2300, reference, FrameType::I), 19);
    assert_eq!(
        at(2800, reference, FrameType::P),
        27,
        "one QP per CRF, as x264 (record 10.4)"
    );
    let mut last = 0;
    for h in [1800, 2300, 2800, 3300] {
        let qp = at(h, reference, FrameType::I);
        assert!(qp > last, "crf {h}: QP {qp} not above {last}");
        last = qp;
    }
    // More complex frames get a somewhat higher QP (qcomp 0.6), never a lower one.
    assert!(at(2300, 4 * reference, FrameType::P) > at(2300, reference, FrameType::P));
    assert!(at(2300, reference / 4, FrameType::P) < at(2300, reference, FrameType::P));
    // On the model, +5 CRF divides the bitrate by 1.5 to 5 (proof 4.4).
    let frames = content(120, 7);
    let rates: Vec<f64> = [1800, 2300, 2800, 3300]
        .iter()
        .map(|&h| {
            kbps(
                &run(&mut RateController::new(&params(crf(h), 25)), &frames, i_only, &MODEL),
                25,
            )
        })
        .collect();
    for w in rates.windows(2) {
        let ratio = w[0] / w[1];
        assert!((1.5..=5.0).contains(&ratio), "rates {rates:?}: step ratio {ratio}");
    }
}

#[test]
fn abr_accuracy_on_the_model() {
    for (seed, target) in [(1, 4000), (2, 10_000), (3, 20_000)] {
        let frames = content(300, seed);
        for (name, ty) in [("I only", i_only as fn(usize) -> FrameType), ("GOP 30", gop30)] {
            let mut rc = RateController::new(&params(
                RateControl::Abr {
                    kbps: target,
                    vbv: None,
                },
                25,
            ));
            let got = kbps(&run(&mut rc, &frames, ty, &MODEL), 25);
            let err = got / f64::from(target) - 1.0;
            assert!(
                err.abs() <= 0.03,
                "{name}, target {target}: {got:.0} kbit/s ({:+.1}%)",
                100.0 * err
            );
        }
    }
}

#[test]
fn ratetol() {
    // A smaller tolerance repays a deviation faster: the worst running error after the first
    // second is smaller.
    let frames = content(300, 11);
    let worst = |ratetol| {
        let mut p = params(RateControl::Abr { kbps: 8000, vbv: None }, 25);
        p.rc.ratetol_x100 = ratetol;
        let out = run(&mut RateController::new(&p), &frames, i_only, &MODEL);
        let mut total = 0.0;
        let mut worst: f64 = 0.0;
        for (n, &(_, b)) in out.iter().enumerate() {
            total += b as f64;
            if n >= 25 {
                worst = worst.max((total / ((n + 1) as f64 * 8000.0 * 1000.0 / 25.0) - 1.0).abs());
            }
        }
        worst
    };
    assert!(
        worst(10) < worst(400),
        "ratetol 0.1: {} vs 4.0: {}",
        worst(10),
        worst(400)
    );
}

#[test]
fn qp_bounds() {
    // qpmin/qpmax clamp the frame QP; values above 51 act as 51 (COMPAT C23, Q28).
    let c = cost(900);
    let mut p = params(crf(5100), 25);
    p.rc.qp_max = 40;
    assert_eq!(RateController::new(&p).plan(FrameType::P, &c), 40);
    let mut p = params(crf(1000), 25);
    p.rc.qp_min = 60;
    p.rc.qp_max = 81;
    assert_eq!(RateController::new(&p).plan(FrameType::P, &c), 51);
    assert_eq!(RateController::new(&p).plan(FrameType::I, &c), 51);
}

#[test]
fn qpstep_bound() {
    // COMPAT C24: the P-equivalent frame QP moves at most qpstep from one frame to the next,
    // even when the complexity jumps by 16x.
    let mut frames = content(60, 5);
    for f in &mut frames[30..] {
        f.intra *= 16;
        f.inter = f.inter.map(|v| v * 16);
    }
    for step in [1u8, 4] {
        let mut p = params(RateControl::Abr { kbps: 8000, vbv: None }, 25);
        p.rc.qp_step = step;
        let out = run(&mut RateController::new(&p), &frames, i_only, &MODEL);
        for w in out.windows(2) {
            assert!(
                w[0].0.abs_diff(w[1].0) <= step,
                "qpstep {step}: {} then {}",
                w[0].0,
                w[1].0
            );
        }
        let jumped = out[29].0.abs_diff(out[45].0);
        assert!(jumped > step, "the QP must follow the jump at all (moved {jumped})");
    }
}

#[test]
fn aq_only_in_adaptive_modes() {
    // AQ on explicitly: the synthetic rows are ultrafast's, which has it off (WP9 round 2).
    let mut on = params(crf(2300), 25);
    on.rc.aq = avocet_core::params::Aq::Variance { strength_x100: 100 };
    assert_eq!(RateController::new(&on).aq_strength_x100(), Some(100));
    assert_eq!(RateController::new(&params(crf(2300), 25)).aq_strength_x100(), None);
    let mut p = params(RateControl::Abr { kbps: 1000, vbv: None }, 25);
    p.rc.aq = avocet_core::params::Aq::Off;
    assert_eq!(RateController::new(&p).aq_strength_x100(), None);
}

#[test]
fn lossless_codes_every_frame_at_qp_0() {
    // CQP 0 and CRF below 1 are lossless (WP8): every frame at QP 0, no I offset, no AQ.
    // Lossy modes never reach QP 0 (13.5: the bypass flag would make it lossless).
    let c = cost(900);
    for rate in [RateControl::Cqp { qp: 0 }, crf(50)] {
        let rc = RateController::new(&params(rate, 25));
        assert_eq!(rc.plan(FrameType::I, &c), 0, "{rate:?}");
        assert_eq!(rc.plan(FrameType::P, &c), 0, "{rate:?}");
        assert_eq!(rc.aq_strength_x100(), None, "{rate:?}");
    }
    let mut p = params(crf(100), 25);
    p.rc.qp_min = 0;
    assert!(
        RateController::new(&p).plan(FrameType::I, &cost(1)) >= 1,
        "CRF 1 is lossy"
    );
}
