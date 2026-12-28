//! The refinement compares by its own metric, and the search returns costs by the decision's
//! metric, so that they compare with the intra and B candidates whatever refined them.

use avocet_core::analysis::motion::{Candidate, InterParams, MbSearch};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::search::mvd_bits;
use avocet_core::inter::weight::PredWeights;
use avocet_core::inter::{Area, BlockMotion, Mv, MvLimits};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::{Geometry, Metric, Motion, SearchPattern, SubpelRing};

const LAMBDA: u32 = 4;
const METRICS: [Metric; 2] = [Metric::Satd, Metric::Sad];

/// A smooth wave with noise on it, so the two metrics often prefer different vectors.
fn picture() -> Picture {
    let mut pic = Picture::new(&Geometry::new(96, 96).expect("geometry"));
    let mut s = 0x9e37_79b9u32;
    for y in 0..96 {
        for x in 0..96 {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            pic.y
                .set(x, y, (90 + (x * x / 40 + y * 3) % 90 + (s % 40) as usize) as u8);
        }
    }
    pic
}

fn search(r: &RefPicture, src: &[u8; 256], subpel_metric: Metric, metric: Metric, k: &Kernels) -> Candidate {
    let zero = Some(BlockMotion {
        ref_idx: 0,
        mv: Mv::ZERO,
    });
    let nb = MotionNb {
        left: [zero; 4],
        top: [zero; 4],
        top_right: zero,
        top_left: zero,
    };
    let refs = [r];
    let ip = InterParams {
        refs: &refs,
        search: &refs,
        weights: PredWeights::NONE,
        scroll: &[],
        near: &[],
        motion: Motion {
            method: SearchPattern::Diamond,
            range: 16,
            subpel: 2,
            subpel_ring: SubpelRing::Square,
            subpel_metric,
            partitions: false,
            every_half: false,
            early_skip: true,
        },
        limits: MvLimits {
            x: (-8192, 8191),
            y: (-2048, 255),
        },
    };
    let s = MbSearch {
        addr: 0,
        src,
        x0: 32,
        y0: 32,
        nb: &nb,
        ip: &ip,
        lambda: LAMBDA,
        metric,
        k,
    };
    s.best_16x16(Mv::ZERO)
}

#[test]
fn costs_are_by_the_decision_metric_and_vectors_by_the_refinement_metric() {
    let k = Kernels::new(Isa::from_env().expect("AVOCET_SIMD"));
    let pic = picture();
    let r = RefPicture::new(&pic, 0, 0);
    let mut parted = 0;
    for n in 0..32usize {
        // Between two source positions, so that no whole-sample vector fits exactly.
        let src: [u8; 256] = core::array::from_fn(|i| {
            let (x, y) = (32 + i % 16 + n % 4, 32 + i / 16 + n / 8);
            pic.y.at(x, y).midpoint(pic.y.at(x + n % 3, y + 1)) ^ (n * i % 7) as u8
        });
        let vector = METRICS.map(|refined_by| {
            METRICS.map(|metric| {
                let c = search(&r, &src, refined_by, metric, &k);
                let mv = c.pred.mv[0];
                let area = Area {
                    x: 32,
                    y: 32,
                    w: 16,
                    h: 16,
                };
                let mut pred = [0u8; 256];
                predict_luma(&r, area, mv, &mut pred, 16, &k);
                let want = k.distortion_n(metric, &src, &pred, 16) + LAMBDA * mvd_bits(mv, Mv::ZERO);
                assert_eq!(c.cost, want, "{n}: refined by {refined_by:?}, cost by {metric:?}");
                mv
            })
        });
        for by in vector {
            assert_eq!(by[0], by[1], "{n}: the decision metric moved the vector");
        }
        parted += usize::from(vector[0][0] != vector[1][0]);
    }
    assert!(parted > 0, "the refinement metric never changed a vector");
}
