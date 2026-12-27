//! Who reads a frame's inter cost: the bit predictors (ABR, and a VBV), and the scene-cut
//! test. CRF alone plans from the intra cost only, so without those nothing reads it and the
//! lookahead need not search for it.

use avocet_core::params::{Crf, Fps, FrameSize, Params, Preset, RateControl, Vbv};
use avocet_core::ratecontrol::{FrameCost, FrameType, RateController, Verdict, reads_inter_costs};

fn params(preset: Preset, rate: RateControl) -> Params {
    let size = FrameSize { width: 64, height: 64 };
    Params::from_preset(preset, size, Fps { num: 25, den: 1 }, rate)
}

const VBV: Option<Vbv> = Some(Vbv {
    maxrate_kbps: 1000,
    bufsize_kbit: 2000,
});

fn crf(vbv: Option<Vbv>) -> RateControl {
    RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv,
    }
}

#[test]
fn crf_without_vbv_or_cuts_reads_no_inter_cost() {
    // ultrafast has no scene-cut detection; superfast has.
    assert!(!reads_inter_costs(&params(Preset::Ultrafast, crf(None))));
    assert!(reads_inter_costs(&params(Preset::Superfast, crf(None))), "scene cuts");
    assert!(
        reads_inter_costs(&params(Preset::Ultrafast, crf(VBV))),
        "a VBV predicts bits"
    );
    let abr = RateControl::Abr { kbps: 800, vbv: None };
    assert!(reads_inter_costs(&params(Preset::Ultrafast, abr)), "ABR predicts bits");
    assert!(!reads_inter_costs(&params(
        Preset::Ultrafast,
        RateControl::Cqp { qp: 26 }
    )));
}

#[test]
fn crf_plans_and_commits_p_frames_without_an_inter_cost() {
    let mut rc = RateController::new(&params(Preset::Ultrafast, crf(None)));
    let i = FrameCost {
        intra: 600 * 16,
        inter: None,
        histogram_change: None,
        mbs: 16,
    };
    for (seq, ty) in [FrameType::I, FrameType::P, FrameType::B, FrameType::P]
        .into_iter()
        .enumerate()
    {
        let qp = rc.plan_frame(seq as u64, ty, &i);
        assert_eq!(rc.commit(seq as u64, ty, &i, qp, 10_000), Verdict::Accept);
    }
}
