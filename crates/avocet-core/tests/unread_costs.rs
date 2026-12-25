//! WP9 round 4, step 4: work nothing reads is skipped. Under CQP the rate controller reads no
//! frame cost (so the driver skips the half-resolution pass when the keyframe planner looks
//! for no scene cuts either), and deblocking skips a macroblock whose largest QP leaves
//! alpha at 0 for luma and chroma.

mod synth;

use avocet_core::deblock::filter::Thresholds;
use avocet_core::params::{Crf, RateControl};
use avocet_core::ratecontrol::{FrameCost, FrameType, RateController, Verdict};
use avocet_core::transform::scale::chroma_qp;
use synth::{MBS, params};

fn cost() -> FrameCost {
    FrameCost {
        intra: 900 * u64::from(MBS),
        inter: Some(300 * u64::from(MBS)),
        histogram_change: Some(30),
        mbs: MBS,
    }
}

#[test]
fn only_cqp_reads_no_costs() {
    let crf = Crf::from_hundredths(2300);
    for (rate, reads) in [
        (RateControl::Cqp { qp: 26 }, false),
        (RateControl::Cqp { qp: 0 }, false),
        (RateControl::Crf { crf, vbv: None }, true),
        (RateControl::Abr { kbps: 2000, vbv: None }, true),
    ] {
        assert_eq!(RateController::new(&params(rate, 25)).reads_costs(), reads, "{rate:?}");
    }
}

#[test]
fn cqp_codes_the_same_without_costs() {
    let (mut with, mut without) = (
        RateController::new(&params(RateControl::Cqp { qp: 30 }, 25)),
        RateController::new(&params(RateControl::Cqp { qp: 30 }, 25)),
    );
    for (i, ty) in [FrameType::I, FrameType::P, FrameType::P, FrameType::I, FrameType::P]
        .into_iter()
        .enumerate()
    {
        let seq = i as u64;
        let (a, b) = (
            with.plan_frame(seq, ty, &cost()),
            without.plan_frame(seq, ty, &FrameCost::UNREAD),
        );
        assert_eq!(a, b, "frame {i}");
        let bits = 40_000 + 9_000 * i as u64;
        assert_eq!(with.commit(seq, ty, &cost(), a, bits), Verdict::Accept);
        assert_eq!(without.commit(seq, ty, &FrameCost::UNREAD, b, bits), Verdict::Accept);
    }
}

/// The deblocking skip is sound: when the largest QP q of an edge's macroblocks gives alpha 0
/// (luma at q, chroma at its chroma QP), every pair of QPs up to q does too.
#[test]
fn alpha_zero_at_the_largest_qp_bounds_every_edge() {
    for offset_a in (-12..=12).step_by(2) {
        for cqo in -12i8..=12 {
            for q in 0u8..=51 {
                let at_most = |q: u8| Thresholds::new(q, q, offset_a, 0).alpha;
                if at_most(q) != 0 || at_most(chroma_qp(q, cqo)) != 0 {
                    continue;
                }
                for p in 0..=q {
                    for r in 0..=q {
                        assert_eq!(Thresholds::new(p, r, offset_a, 0).alpha, 0, "luma {p} {r}");
                        let (cp, cr) = (chroma_qp(p, cqo), chroma_qp(r, cqo));
                        assert_eq!(Thresholds::new(cp, cr, offset_a, 0).alpha, 0, "chroma {cp} {cr}");
                    }
                }
            }
        }
    }
}
