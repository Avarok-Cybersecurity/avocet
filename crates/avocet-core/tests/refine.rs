//! Sub-sample refinement visits the neighbours its ring names: with `SubpelRing::Square` a
//! diagonal half-sample vector is reached in one step, with `SubpelRing::Cross` only the four
//! horizontal and vertical neighbours are tried.

use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::search::{Block, Search, Window};
use avocet_core::inter::{Area, Mv};
use avocet_core::params::{Geometry, Metric, SubpelRing};

/// A textured picture (an xorshift sequence), so every vector predicts differently.
fn picture() -> Picture {
    let geo = Geometry::new(64, 64).expect("geometry");
    let mut pic = Picture::new(&geo);
    let mut s = 0x2545_f491_4f6c_dd1du64;
    for y in 0..64 {
        for x in 0..64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            pic.y.set(x, y, (s >> 56) as u8);
        }
    }
    pic
}

/// Refines from (0, 0) a 16x16 block whose source is the reference predicted at `target`.
fn refine(target: Mv, level: u8, ring: SubpelRing) -> Mv {
    let r = RefPicture::new(&picture(), 0, 0);
    let area = Area {
        x: 16,
        y: 16,
        w: 16,
        h: 16,
    };
    let mut src = [0u8; 256];
    predict_luma(
        &r,
        area,
        target,
        &mut src,
        16,
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    );
    let s = Search {
        r: &r,
        block: Block {
            src: &src,
            stride: 16,
            area,
        },
        mvp: Mv::new(0, 0),
        lambda: 0,
        window: Window {
            lo: Mv::new(-32, -32),
            hi: Mv::new(32, 32),
        },
        k: &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    };
    let start = Mv::new(0, 0);
    let by = |metric| s.refine((start, s.subpel_cost(start, metric)), level, ring, metric).0;
    let (satd, sad) = (by(Metric::Satd), by(Metric::Sad));
    assert_eq!(satd, sad, "an exact match is best by either metric");
    satd
}

#[test]
fn square_reaches_the_diagonal_half_sample() {
    for target in [
        Mv::new(2, 2),
        Mv::new(-2, 2),
        Mv::new(2, -2),
        Mv::new(-2, -2),
        Mv::new(2, 0),
    ] {
        assert_eq!(refine(target, 1, SubpelRing::Square), target, "{target:?}");
    }
}

#[test]
fn cross_tries_only_the_four_axis_neighbours() {
    for target in [Mv::new(2, 2), Mv::new(-2, 2), Mv::new(2, -2), Mv::new(-2, -2)] {
        let got = refine(target, 1, SubpelRing::Cross);
        assert!(got.x == 0 || got.y == 0, "{target:?}: Cross reached {got:?}");
    }
    for target in [Mv::new(2, 0), Mv::new(0, -2)] {
        assert_eq!(refine(target, 1, SubpelRing::Cross), target, "{target:?}");
    }
    // The quarter-sample step tries the cross around the half-sample winner.
    assert_eq!(refine(Mv::new(3, 0), 2, SubpelRing::Cross), Mv::new(3, 0));
}
