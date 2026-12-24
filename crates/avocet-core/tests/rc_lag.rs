//! Rate control with frames in flight (design 20, decision D2): frame n's QP may depend on
//! the bits of frames up to n - 1 - lag only, where the lag is a function of the rate mode,
//! never of how many frames a driver codes at once. The controller holds commits that
//! arrive early and applies exactly the due ones when the next frame is planned, so a
//! driver that commits every frame at once and one that commits late plan the same QPs.

mod synth;

use avocet_core::params::{Crf, RateControl, Vbv};
use avocet_core::ratecontrol::{ABR_LAG, FrameType, RateController, Verdict};
use synth::{MODEL, content, gop30, params};

fn crf() -> RateControl {
    RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: None,
    }
}

fn abr() -> RateControl {
    RateControl::Abr { kbps: 2000, vbv: None }
}

fn vbv() -> Option<Vbv> {
    Some(Vbv {
        maxrate_kbps: 2000,
        bufsize_kbit: 2000,
    })
}

/// Plans and commits 120 frames, committing each frame `delay` frames after it is planned
/// (as a driver with `delay + 1` frames in flight would, the earliest it may); returns the QPs.
fn run_delayed(rate: RateControl, delay: u64) -> Vec<u8> {
    let mut rc = RateController::new(&params(rate, 25));
    let frames = content(120, 11);
    let mut planned: Vec<(u64, FrameType, u8)> = Vec::new();
    let mut next_commit = 0u64;
    let commit = |rc: &mut RateController, (seq, ty, qp): (u64, FrameType, u8)| {
        let cost = &frames[seq as usize];
        let bits = MODEL.bits(cost.for_type(ty), qp);
        assert_eq!(rc.commit(seq, ty, cost, qp, bits), Verdict::Accept);
    };
    for seq in 0..frames.len() as u64 {
        while !rc.can_plan(seq) || (next_commit + delay < seq && next_commit < seq) {
            commit(&mut rc, planned[next_commit as usize]);
            next_commit += 1;
        }
        let ty = gop30(seq as usize);
        let qp = rc.plan_frame(seq, ty, &frames[seq as usize]);
        planned.push((seq, ty, qp));
    }
    planned.iter().map(|p| p.2).collect()
}

#[test]
fn lags_follow_the_rate_mode() {
    let lag = |rate| RateController::new(&params(rate, 25)).lag();
    assert_eq!(lag(RateControl::Cqp { qp: 26 }), None);
    assert_eq!(lag(crf()), None);
    assert_eq!(lag(abr()), Some(ABR_LAG));
    assert_eq!(lag(RateControl::Abr { kbps: 2000, vbv: vbv() }), Some(0));
    let crf_vbv = RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: vbv(),
    };
    assert_eq!(lag(crf_vbv), Some(0));
}

#[test]
fn abr_plans_do_not_depend_on_when_commits_arrive() {
    let at_once = run_delayed(abr(), 0);
    for delay in [1, 2, ABR_LAG] {
        assert_eq!(run_delayed(abr(), delay), at_once, "commits {delay} frames late");
    }
}

#[test]
fn crf_plans_do_not_wait_for_commits() {
    let at_once = run_delayed(crf(), 0);
    assert_eq!(run_delayed(crf(), 1000), at_once);
    let mut rc = RateController::new(&params(crf(), 25));
    assert!(rc.can_plan(1_000_000), "CRF without a VBV plans any frame at once");
    let c = content(2, 1);
    let (a, b) = (
        rc.plan_frame(0, FrameType::I, &c[0]),
        rc.plan_frame(1, FrameType::P, &c[1]),
    );
    assert!(a > 0 && b > 0);
}

#[test]
fn abr_waits_for_the_frame_lag_frames_back() {
    let mut rc = RateController::new(&params(abr(), 25));
    let c = content(ABR_LAG as usize + 3, 5);
    for seq in 0..=ABR_LAG {
        assert!(rc.can_plan(seq), "frame {seq} needs no commit yet");
        let _ = rc.plan_frame(seq, gop30(seq as usize), &c[seq as usize]);
    }
    assert!(!rc.can_plan(ABR_LAG + 1), "frame lag + 1 needs frame 0's bits");
    let qp = rc.plan(FrameType::I, &c[0]);
    assert_eq!(rc.commit(0, FrameType::I, &c[0], qp, 400_000), Verdict::Accept);
    assert!(rc.can_plan(ABR_LAG + 1));
    assert!(!rc.can_plan(ABR_LAG + 2));
}

#[test]
fn vbv_plans_each_frame_after_the_one_before_is_committed() {
    let mut rc = RateController::new(&params(RateControl::Abr { kbps: 2000, vbv: vbv() }, 25));
    let c = content(3, 2);
    assert!(rc.can_plan(0) && !rc.can_plan(1));
    let qp = rc.plan_frame(0, FrameType::I, &c[0]);
    let bits = MODEL.bits(c[0].intra, qp);
    let _ = rc.commit(0, FrameType::I, &c[0], qp, bits);
    assert!(rc.can_plan(1) && !rc.can_plan(2));
}

#[test]
#[should_panic(expected = "commit")]
fn planning_without_the_due_commit_panics() {
    let mut rc = RateController::new(&params(abr(), 25));
    let c = content(ABR_LAG as usize + 2, 5);
    for seq in 0..=ABR_LAG + 1 {
        let _ = rc.plan_frame(seq, FrameType::I, &c[seq as usize]);
    }
}
