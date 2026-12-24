//! SATD wxh (w 4, 8, 16; h a multiple of 4) and the raster 4x4 SATD.

use super::common::{buffer, every_isa, reference};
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
        for w in [16, 8, 4] {
            assert_eq!(
                (k.satd)(&a, 64, &b, 64, w, 32),
                (r.satd)(&a, 64, &b, 64, w, 32),
                "{name} {w}"
            );
        }
        let (s, p): ([u8; 16], [u8; 16]) = (a[..16].try_into().unwrap(), b[..16].try_into().unwrap());
        assert_eq!((k.satd4x4)(&s, &p), (r.satd4x4)(&s, &p), "{name}");
    }
}
