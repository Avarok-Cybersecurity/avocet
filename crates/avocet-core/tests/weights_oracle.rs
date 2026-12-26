//! `analysis::weights::estimate` against its first formulation: per-sample 64-bit sums over
//! both pictures together, and the weighted rows made with `weigh` row by row. The encoder's
//! faster sums must decide exactly the same weights, including on pictures large and bright
//! enough to overflow narrower accumulators.

use avocet_core::analysis::weights::estimate;
use avocet_core::frame::{Picture, Plane};
use avocet_core::inter::weight::{PredWeights, Weight, weigh};
use avocet_core::params::Geometry;
use proptest::prelude::*;

const DENOM: u8 = 6;
const IDENTITY: Weight = Weight { weight: 64, offset: 0 };

fn stats(src: &Plane, r: &Plane) -> [u64; 5] {
    let mut st = [0u64; 5];
    for y in 0..src.height() {
        for (&x, &p) in src.row(y).iter().zip(r.row(y)) {
            let (x, p) = (u64::from(x), u64::from(p));
            st = [st[0] + 1, st[1] + x, st[2] + p, st[3] + x * x, st[4] + p * p];
        }
    }
    st
}

fn fit([n, s, r, ss, rr]: [u64; 5]) -> Option<Weight> {
    let n128 = u128::from(n);
    let var_s = n128 * u128::from(ss) - u128::from(s) * u128::from(s);
    let var_r = n128 * u128::from(rr) - u128::from(r) * u128::from(r);
    if var_r == 0 {
        return None;
    }
    let w = ((var_s << 14) / var_r).isqrt().div_ceil(2) as i64;
    let num = 64 * s as i64 - w * r as i64;
    let den = 64 * n as i64;
    let o = (2 * num + den).div_euclid(2 * den);
    (w <= 127 && (-128..=127).contains(&o)).then_some(Weight {
        weight: w as i16,
        offset: o as i16,
    })
}

fn differences(src: &Plane, r: &Plane, wt: Weight) -> (u64, u64) {
    let (mut plain, mut weighted) = (0u64, 0u64);
    for y in (0..src.height()).step_by(4) {
        let mut row = r.row(y).to_vec();
        let n = row.len();
        weigh(&mut row, n, n, 1, DENOM, wt);
        for ((&x, &p), &q) in src.row(y).iter().zip(r.row(y)).zip(&row) {
            plain += u64::from(x.abs_diff(p));
            weighted += u64::from(x.abs_diff(q));
        }
    }
    (plain, weighted)
}

fn worth((plain, weighted): (u64, u64)) -> bool {
    16 * weighted < 15 * plain
}

fn oracle(src: &Picture, r: &Picture) -> PredWeights {
    let luma = fit(stats(&src.y, &r.y))
        .filter(|&w| w != IDENTITY)
        .filter(|&w| worth(differences(&src.y, &r.y, w)));
    let fits = [(&src.cb, &r.cb), (&src.cr, &r.cr)].map(|(s, p)| fit(stats(s, p)));
    let chroma = match fits {
        [Some(cb), Some(cr)] if [cb, cr] != [IDENTITY; 2] => {
            let (pb, wb) = differences(&src.cb, &r.cb, cb);
            let (pr, wr) = differences(&src.cr, &r.cr, cr);
            worth((pb + pr, wb + wr)).then_some([cb, cr])
        }
        _ => None,
    };
    let denom = |on: bool| if on { DENOM } else { 0 };
    PredWeights {
        luma_log2_denom: denom(luma.is_some()),
        chroma_log2_denom: denom(chroma.is_some()),
        luma,
        chroma,
    }
}

/// A picture of `w` x `h` whose samples are `base` plus a pattern of amplitude `amp` and
/// noise from `seed`, scaled about `pivot` by `num / 16` (a fade when `num` is not 16).
fn picture(w: u32, h: u32, base: i32, amp: i32, seed: u32, num: i32) -> Picture {
    let geo = Geometry::new(w, h).expect("size");
    let mut pic = Picture::new(&geo);
    let mut s = seed;
    let planes: [(&mut Plane, i32); 3] = [(&mut pic.y, 0), (&mut pic.cb, 128), (&mut pic.cr, 128)];
    for (p, pivot) in planes {
        for y in 0..p.height() {
            for x in 0..p.width() {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let v = base + ((x + 2 * y) as i32 % (amp + 1)) + (s >> 16) as i32 % (amp / 4 + 1);
                let v = pivot + (((v - pivot) * num + 8) >> 4);
                p.set(x, y, v.clamp(0, 255) as u8);
            }
        }
    }
    pic
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn estimate_matches_the_first_formulation(
        (w, h) in (1u32..=6, 1u32..=5).prop_map(|(a, b)| (16 * a, 16 * b)),
        base in 0i32..=200,
        amp in 0i32..=120,
        seeds in (any::<u32>(), any::<u32>()),
        num in 4i32..=24,
        shift in -20i32..=20,
    ) {
        let r = picture(w, h, base, amp, seeds.0, 16);
        let src = picture(w, h, base + shift, amp, seeds.1, num);
        prop_assert_eq!(estimate(&src, &r), oracle(&src, &r));
        prop_assert_eq!(estimate(&r, &src), oracle(&r, &src));
    }
}

/// 1080p near full scale: per-picture sums far beyond 32 bits.
#[test]
fn bright_1080p_pictures_match_the_first_formulation() {
    let r = picture(1920, 1088, 200, 55, 3, 16);
    for num in [10, 14, 16, 19] {
        let src = picture(1920, 1088, 190, 60, 4, num);
        let w = estimate(&src, &r);
        assert_eq!(w, oracle(&src, &r), "fade {num}/16");
        if num <= 16 {
            assert_eq!(w.luma.is_some(), num != 16, "fade {num}/16 weights luma");
        }
    }
}
