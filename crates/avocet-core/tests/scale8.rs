//! 8.5.13.1 for a flat scaling matrix (weightScale8x8 = 16): Equations 8-356 and 8-357 with
//! LevelScale8x8 from normAdjust8x8 (8-316 to 8-318).

mod common;

use avocet_core::transform::scale::scale8x8;
use common::def8::scale_by_equations;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn scale8x8_is_8_356_and_8_357(c in prop::collection::vec(-2063i32..=2063, 64), qp in 0u8..=51) {
        let c: [i32; 64] = c.try_into().unwrap();
        prop_assert_eq!(scale8x8(&c, qp), scale_by_equations(&c, qp));
    }
}
