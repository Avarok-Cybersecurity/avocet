//! SAD 16xh and 8xh.

use super::common::{buffer, every_isa, reference};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn sad_equals_portable(
        a in buffer(64 * 34),
        b in buffer(64 * 34),
        (sa, sb) in (16usize..64, 16usize..64),
        (oa, ob) in (0usize..32, 0usize..32),
        h in 1usize..=32,
    ) {
        let r = reference();
        for (name, k) in every_isa() {
            for w in [16, 8] {
                let (x, y) = (&a[oa..], &b[ob..]);
                prop_assert_eq!(k.sad_wh(w, x, sa, y, sb, h), r.sad_wh(w, x, sa, y, sb, h), "{} w {}", name, w);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn sad_x4_equals_four_portable_sads(
        a in buffer(64 * 34),
        b in buffer(64 * 40),
        (sa, sb) in (16usize..64, 16usize..64),
        oa in 0usize..32,
        ob in prop::array::uniform4(0usize..64),
        h in 1usize..=32,
    ) {
        let r = reference();
        let refs = ob.map(|o| &b[o..]);
        for (name, k) in every_isa() {
            for (w, x4) in [(16, k.sad16_x4), (8, k.sad8_x4)] {
                let want = refs.map(|y| r.sad_wh(w, &a[oa..], sa, y, sb, h));
                prop_assert_eq!(x4(&a[oa..], sa, refs, sb, h), want, "{} w {}", name, w);
            }
        }
    }
}

#[test]
fn sad_of_the_largest_blocks_and_differences() {
    let (hi, lo) = (vec![255u8; 64 * 128], vec![0u8; 64 * 128]);
    for (name, k) in every_isa() {
        for (x, y) in [(&hi, &lo), (&lo, &hi)] {
            assert_eq!((k.sad16)(x, 64, y, 64, 128), 255 * 16 * 128, "{name}");
            assert_eq!((k.sad8)(x, 64, y, 64, 128), 255 * 8 * 128, "{name}");
        }
    }
}

#[test]
#[should_panic(expected = "range end index")]
fn sad_refuses_a_short_buffer() {
    // The last row would read past the end: every ISA must bounds-check, not read on.
    let (a, b) = (vec![0u8; 16 * 16 - 1], vec![0u8; 16 * 16]);
    for (_, k) in every_isa() {
        let _ = (k.sad16)(&a, 16, &b, 16, 16);
    }
}
