//! The SAD kernel against its definition, for both block widths, every block height the
//! searches use, strides wider than the block, and the largest differences (WP9).

use avocet_core::kernels::sad::sad_wh;
use proptest::prelude::*;

fn definition(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (y, x)))
        .map(|(y, x)| u32::from(a[y * sa + x].abs_diff(b[y * sb + x])))
        .sum()
}

proptest! {
    #[test]
    fn sad_is_the_sum_of_absolute_differences(
        a in prop::collection::vec(any::<u8>(), 24 * 16),
        b in prop::collection::vec(any::<u8>(), 20 * 16),
        shape in 0usize..5,
    ) {
        let (w, h) = [(16, 16), (16, 8), (8, 16), (8, 8), (8, 4)][shape];
        prop_assert_eq!(sad_wh(w, &a, 24, &b, 20, h), definition(&a, 24, &b, 20, w, h));
    }
}

#[test]
fn largest_differences() {
    let (a, b) = ([255u8; 256], [0u8; 256]);
    for (x, y) in [(&a, &b), (&b, &a)] {
        assert_eq!(sad_wh(16, x, 16, y, 16, 16), 255 * 256);
        assert_eq!(sad_wh(8, x, 16, y, 16, 16), 255 * 128);
    }
}
