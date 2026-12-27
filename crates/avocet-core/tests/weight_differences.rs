//! The differences that decide whether a P picture is weighted (`analysis::weights`) against
//! a sum over the samples of every fourth row, one at a time.

use avocet_core::analysis::weights::differences;
use avocet_core::frame::Plane;
use avocet_core::inter::weight::Weight;
use proptest::prelude::*;

fn literal(src: &Plane, r: &Plane, wt: Weight) -> (u64, u64) {
    let (mut plain, mut weighted) = (0, 0);
    for y in (0..src.height()).step_by(4) {
        for x in 0..src.width() {
            let (s, p) = (i32::from(src.at(x, y)), i32::from(r.at(x, y)));
            let q = (((p * i32::from(wt.weight) + 32) >> 6) + i32::from(wt.offset)).clamp(0, 255);
            plain += u64::from(s.abs_diff(p));
            weighted += u64::from(s.abs_diff(q));
        }
    }
    (plain, weighted)
}

/// Samples anywhere in 0..=255, a quarter of them at each end.
fn plane(w: usize, h: usize, seed: &mut u64) -> Plane {
    let mut p = Plane::new(w, h);
    for v in p.data_mut() {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *v = match *seed >> 62 {
            0 => 0,
            1 => 255,
            _ => (*seed >> 32) as u8,
        };
    }
    p
}

proptest! {
    #[test]
    fn differences_are_the_samples(
        (w, h) in (1usize..=70, 1usize..=20),
        mut seed in any::<u64>(),
        (weight, offset) in (0i16..=127, -128i16..=127),
    ) {
        let (src, r) = (plane(8 * w, h, &mut seed), plane(8 * w, h, &mut seed));
        let wt = Weight { weight, offset };
        prop_assert_eq!(differences(&src, &r, wt), literal(&src, &r, wt));
    }
}

/// The largest sum of one run, and rows longer than one.
#[test]
fn differences_hold_at_the_extremes_and_on_long_rows() {
    let mut seed = 7;
    let wt = Weight { weight: 63, offset: 1 };
    for w in [4096, 4112, 8200] {
        let (src, r) = (plane(w, 5, &mut seed), plane(w, 5, &mut seed));
        assert_eq!(differences(&src, &r, wt), literal(&src, &r, wt), "{w} noise");
        let (zero, mut white) = (Plane::new(w, 5), Plane::new(w, 5));
        white.data_mut().fill(255);
        assert_eq!(differences(&zero, &white, wt), literal(&zero, &white, wt), "{w} white");
        assert_eq!(differences(&white, &zero, wt), literal(&white, &zero, wt), "{w} black");
    }
}
