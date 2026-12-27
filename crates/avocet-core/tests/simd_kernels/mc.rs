//! Motion compensation: the rounded average of two blocks, and chroma interpolation.

use super::common::{buffer, every_isa, reference};
use avocet_core::kernels::Kernels;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn avg2_equals_portable(
        a in buffer(64 * 17),
        b in buffer(64 * 17),
        (sa, sb, ds) in (16usize..64, 16usize..64, 16usize..64),
        (oa, ob, od) in (0usize..32, 0usize..32, 0usize..32),
        h in 1usize..=16,
    ) {
        let r = reference();
        for (name, k) in every_isa() {
            for w in [16, 8, 4] {
                let (mut got, mut want) = (vec![7u8; 64 * 17 + 32], vec![7u8; 64 * 17 + 32]);
                (k.avg2)(&mut got[od..], ds, &a[oa..], sa, &b[ob..], sb, w, h);
                (r.avg2)(&mut want[od..], ds, &a[oa..], sa, &b[ob..], sb, w, h);
                prop_assert_eq!(got, want, "{} {}x{}", name, w, h);
            }
        }
    }

    #[test]
    fn chroma_mc_equals_portable(
        src in buffer(64 * 18),
        (ss, ds) in (9usize..64, 8usize..64),
        (os, od) in (0usize..32, 0usize..32),
        h in 1usize..=16,
        (xf, yf) in (0u8..8, 0u8..8),
    ) {
        let r = reference();
        for (name, k) in every_isa() {
            for w in [8, 4] {
                let (mut got, mut want) = (vec![7u8; 64 * 17 + 32], vec![7u8; 64 * 17 + 32]);
                (k.chroma_mc)(&mut got[od..], ds, &src[os..], ss, w, h, xf, yf);
                (r.chroma_mc)(&mut want[od..], ds, &src[os..], ss, w, h, xf, yf);
                prop_assert_eq!(got, want, "{} {}x{} frac {} {}", name, w, h, xf, yf);
            }
        }
    }
}

/// h, v, c and the vertical sums one kernel gives for the six rows of `n` samples in `src`,
/// in buffers that hold 7 where it writes nothing.
fn half_row(k: &Kernels, src: &[u8], n: usize) -> ([Vec<u8>; 3], Vec<i16>) {
    let (mut h, mut v, mut c, mut mid) = (vec![7; n], vec![7; n], vec![7; n], vec![7; n]);
    (k.half_row)(
        &mut h,
        &mut v,
        &mut c,
        &mut mid,
        core::array::from_fn(|r| &src[r * n..(r + 1) * n]),
    );
    ([h, v, c], mid)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    /// Every length from the shortest on, so that a row ends at every point of a step.
    #[test]
    fn half_row_equals_portable(n in 37usize..=170, src in buffer(6 * 170)) {
        let want = half_row(&reference(), &src, n);
        for (name, k) in every_isa() {
            prop_assert_eq!(&half_row(&k, &src, n), &want, "{} {}", name, n);
        }
    }
}

/// Samples that drive the vertical sums, and the centre's sum of them, to both extremes: 0
/// and 255 by the sign of the row's tap, and of the column's, in each of the four pairings.
#[test]
fn half_row_of_the_extreme_sums() {
    let n = 80;
    let positive = |t: usize| [true, false, true, true, false, true][t % 6];
    for case in 0..4 {
        let on = |r: usize, x: usize| (positive(r) ^ (case & 1 != 0)) ^ (!positive(x) && case & 2 != 0);
        let src: Vec<u8> = (0..6 * n).map(|i| if on(i / n, i % n) { 255 } else { 0 }).collect();
        let want = half_row(&reference(), &src, n);
        if case < 2 {
            assert_eq!(want.1[0], [42 * 255, -10 * 255][case], "the extreme itself");
        }
        for (name, k) in every_isa() {
            assert_eq!(half_row(&k, &src, n), want, "{name} case {case}");
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "exhaustive, too slow under Miri; the exact-fit tests run there")]
fn chroma_mc_of_the_extremes_at_every_fraction() {
    let src: Vec<u8> = (0..16 * 17)
        .map(|i| if (i % 16 + i / 16) % 2 == 0 { 255 } else { 0 })
        .collect();
    let r = reference();
    for (name, k) in every_isa() {
        for (w, xf, yf) in (0..8).flat_map(|xf| (0..8).flat_map(move |yf| [(8, xf, yf), (4, xf, yf)])) {
            let (mut got, mut want) = ([0u8; 128], [0u8; 128]);
            (k.chroma_mc)(&mut got, 8, &src, 16, w, 16, xf, yf);
            (r.chroma_mc)(&mut want, 8, &src, 16, w, 16, xf, yf);
            assert_eq!(got, want, "{name} {w} wide, fraction {xf} {yf}");
        }
    }
}
