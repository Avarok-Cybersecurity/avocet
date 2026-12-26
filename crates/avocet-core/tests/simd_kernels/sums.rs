//! Sum and sum of squares of a 16x16 block.

use super::common::{buffer, every_isa, reference};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn mb_sums_equal_portable(p in buffer(64 * 17), stride in 16usize..64, at in 0usize..64) {
        let want = (reference().mb_sums)(&p[at..], stride);
        for (name, k) in every_isa() {
            prop_assert_eq!((k.mb_sums)(&p[at..], stride), want, "{}", name);
        }
    }
}
