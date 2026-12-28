//! The integer search starts from the best candidate wherever it lies in the stream's limits,
//! and the descent's window is centred on that start: a neighbour's vector far from the
//! predicted one is still reached (large motion, where the median lags behind).

use avocet_core::analysis::motion::{InterParams, MbSearch};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::inter::weight::PredWeights;
use avocet_core::inter::{BlockMotion, Mv, MvLimits};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Geometry, Metric, Motion, SearchPattern, SubpelRing};

const W: usize = 192;
const H: usize = 96;

/// White noise, so the SAD has one sharp minimum a descent cannot walk to from afar.
fn noise() -> Picture {
    let geo = Geometry::new(W as u32, H as u32).expect("geometry");
    let mut pic = Picture::new(&geo);
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    for y in 0..H {
        for x in 0..W {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            pic.y.set(x, y, (s >> 56) as u8);
        }
    }
    pic
}

fn at(mv: Mv) -> BlockMotion {
    BlockMotion { ref_idx: 0, mv }
}

/// The 16x16 vector chosen for the macroblock at (32, 32) whose source is the reference
/// `shift` samples to the right, with the left neighbour's vector `left` and every other
/// neighbour at zero (so the predicted vector is zero).
fn chosen(shift: usize, left: Mv) -> Mv {
    let pic = noise();
    let r = RefPicture::new(&pic, 0, 0);
    let (x0, y0) = (32usize, 32usize);
    let mut src = [0u8; 256];
    for y in 0..16 {
        for x in 0..16 {
            src[16 * y + x] = pic.y.at(x0 + shift + x, y0 + y);
        }
    }
    let nb = MotionNb {
        left: [Some(at(left)); 4],
        top: [Some(at(Mv::ZERO)); 4],
        top_right: Some(at(Mv::ZERO)),
        top_left: Some(at(Mv::ZERO)),
    };
    let refs = [&r];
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
            subpel_metric: Metric::Satd,
            partitions: false,
            every_half: false,
            early_skip: true,
        },
        limits: MvLimits {
            x: (-8192, 8191),
            y: (-2048, 255),
        },
    };
    let k = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let s = MbSearch {
        addr: 0,
        src: &src,
        x0: x0 as isize,
        y0: y0 as isize,
        nb: &nb,
        ip: &ip,
        lambda: 4,
        metric: Metric::Satd,
        k: &k,
    };
    s.best_16x16(Mv::ZERO).pred.mv[0]
}

#[test]
fn a_neighbour_vector_beyond_the_range_of_the_prediction_is_reached() {
    // 40 samples: two and a half times the range of 16 around the zero prediction.
    assert_eq!(chosen(40, Mv::new(160, 0)), Mv::new(160, 0));
}

#[test]
fn the_descent_continues_around_a_far_start() {
    // The neighbour is a sample off the motion; the descent from it, in a window centred on
    // it, finds the motion (its window around the prediction would end at 16 samples).
    assert_eq!(chosen(41, Mv::new(160, 0)), Mv::new(164, 0));
}
