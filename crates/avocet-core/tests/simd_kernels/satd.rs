//! SATD wxh (w 4, 8, 16; h a multiple of 4), the raster 4x4 SATD, and the nine Intra_4x4
//! modes' SATDs in one call.

use super::common::{buffer, every_isa, reference};
use avocet_core::intra::Edges;
use avocet_core::intra::pred4x4::{self, Line, TAPS};
use avocet_core::params::Metric;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn satd_equals_portable(
        a in buffer(64 * 34),
        b in buffer(64 * 34),
        (sa, sb) in (16usize..64, 16usize..64),
        (oa, ob) in (0usize..32, 0usize..32),
        rows in 1usize..=8,
    ) {
        let r = reference();
        let h = 4 * rows;
        for (name, k) in every_isa() {
            for w in [16, 8, 4] {
                let (x, y) = (&a[oa..], &b[ob..]);
                prop_assert_eq!((k.satd)(x, sa, y, sb, w, h), (r.satd)(x, sa, y, sb, w, h), "{} {}x{}", name, w, h);
            }
        }
    }

    #[test]
    fn satd4x4_equals_portable(s in buffer(16), p in buffer(16)) {
        let (s, p): ([u8; 16], [u8; 16]) = (s.try_into().unwrap(), p.try_into().unwrap());
        let r = reference();
        for (name, k) in every_isa() {
            prop_assert_eq!((k.satd4x4)(&s, &p), (r.satd4x4)(&s, &p), "{}", name);
        }
    }

    /// Any taps (indices below 48): each mode's SATD is the 4x4 SATD of its gathered prediction.
    #[test]
    fn intra4x4_satd_equals_per_mode(
        s in buffer(16),
        v in buffer(48),
        taps in prop::collection::vec(prop::collection::vec(0u8..48, 16), 9),
    ) {
        let s: [u8; 16] = s.try_into().unwrap();
        let v: [u8; 48] = v.try_into().unwrap();
        let taps: [[u8; 16]; 9] = core::array::from_fn(|m| taps[m].clone().try_into().unwrap());
        let r = reference();
        let want = taps.map(|t| (r.satd4x4)(&s, &t.map(|i| v[usize::from(i)])));
        for (name, k) in every_isa() {
            prop_assert_eq!(k.intra4x4_satd(&s, &v, &taps), want, "{}", name);
            prop_assert_eq!(k.intra4x4_satd(&s, &v, &TAPS), TAPS.map(|t| (r.satd4x4)(&s, &t.map(|i| v[usize::from(i)]))), "{} TAPS", name);
        }
    }

    /// The batch against the per-mode path the mode search used before it: every allowed mode
    /// of real edges, under every availability.
    #[test]
    fn line_satd_all_equals_each_mode(
        s in buffer(16),
        top in buffer(8),
        left in buffer(4),
        corner in any::<u8>(),
        flags in (any::<bool>(), any::<bool>(), any::<bool>()),
    ) {
        let s: [u8; 16] = s.try_into().unwrap();
        let e = Edges {
            top: top.try_into().unwrap(),
            left: left.try_into().unwrap(),
            corner,
            has_top: flags.0,
            has_left: flags.1,
            has_corner: flags.2,
        };
        let line = Line::new(&e);
        for (name, k) in every_isa() {
            let all = line.satd_all(&s, &k);
            for mode in (0..9).filter(|&m| pred4x4::allowed(m, &e)) {
                let one = k.distortion4x4(Metric::Satd, &s, &line.predict(mode));
                prop_assert_eq!(all[usize::from(mode)], one, "{} mode {}", name, mode);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    /// Every size with a compiled-in height (16x16, 16x8, 8x16, 8x8, 8x4, 4x8, 4x4) and the
    /// run-time sizes beside them, each on a buffer that ends where the block does.
    #[test]
    fn satd_at_each_fixed_size_equals_portable(a in buffer(40 * 32), b in buffer(40 * 32), (sa, sb) in (16usize..40, 16usize..40)) {
        let r = reference();
        let sizes = [(16, 16), (16, 8), (8, 16), (8, 8), (8, 4), (4, 8), (4, 4), (16, 4), (16, 12), (16, 32), (8, 12), (4, 16)];
        let mut wrong = Vec::new();
        for (name, k) in every_isa() {
            for (w, h) in sizes {
                let (x, y) = (&a[..(h - 1) * sa + w], &b[..(h - 1) * sb + w]);
                if (k.satd)(x, sa, y, sb, w, h) != (r.satd)(x, sa, y, sb, w, h) {
                    wrong.push(format!("{name} {w}x{h}"));
                }
            }
        }
        prop_assert!(wrong.is_empty(), "wrong: {}", wrong.join(", "));
    }
}

#[test]
#[cfg_attr(miri, ignore = "exhaustive, too slow under Miri; the exact-fit tests run there")]
fn satd_of_the_largest_differences() {
    // A checkerboard of 0 / 255 against its complement: the largest Hadamard coefficients.
    let a: Vec<u8> = (0..64 * 32)
        .map(|i| if (i % 64 + i / 64) % 2 == 0 { 255 } else { 0 })
        .collect();
    let b: Vec<u8> = a.iter().map(|&v| 255 - v).collect();
    let r = reference();
    for (name, k) in every_isa() {
        for (w, h) in [16, 8, 4].into_iter().flat_map(|w| [32, 16, 8, 4].map(|h| (w, h))) {
            assert_eq!(
                (k.satd)(&a, 64, &b, 64, w, h),
                (r.satd)(&a, 64, &b, 64, w, h),
                "{name} {w}x{h}"
            );
        }
        let (s, p): ([u8; 16], [u8; 16]) = (a[..16].try_into().unwrap(), b[..16].try_into().unwrap());
        assert_eq!((k.satd4x4)(&s, &p), (r.satd4x4)(&s, &p), "{name}");
        // Every mode's prediction the complement of the source: the largest 4x4 SATD, nine times.
        let v: [u8; 48] = core::array::from_fn(|i| if i < 16 { p[i] } else { 0 });
        let taps: [[u8; 16]; 9] = [core::array::from_fn(|n| n as u8); 9];
        assert_eq!(
            k.intra4x4_satd(&s, &v, &taps),
            [(r.satd4x4)(&s, &p); 9],
            "{name} intra4x4"
        );
    }
}
