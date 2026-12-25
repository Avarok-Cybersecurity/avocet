//! 8.5.13.1 for a flat scaling matrix (weightScale8x8 = 16): Equations 8-356 and 8-357 with
//! LevelScale8x8 from normAdjust8x8 (8-316 to 8-318).

use avocet_core::transform::scale::scale8x8;
use proptest::prelude::*;

const V: [[i32; 6]; 6] = [
    [20, 18, 32, 19, 25, 24],
    [22, 19, 35, 21, 28, 26],
    [26, 23, 42, 24, 33, 31],
    [28, 25, 45, 26, 35, 33],
    [32, 28, 51, 30, 40, 38],
    [36, 32, 58, 34, 46, 43],
];

fn norm_adjust(m: usize, i: usize, j: usize) -> i32 {
    let col = match (i % 4, j % 4, i % 2, j % 2) {
        (0, 0, _, _) => 0,
        (_, _, 1, 1) => 1,
        (2, 2, _, _) => 2,
        (0, _, _, 1) | (_, 0, 1, _) => 3,
        (0, 2, _, _) | (2, 0, _, _) => 4,
        _ => 5,
    };
    V[m][col]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn scale8x8_is_8_356_and_8_357(c in prop::collection::vec(-2063i32..=2063, 64), qp in 0u8..=51) {
        let c: [i32; 64] = c.try_into().unwrap();
        let (m, e) = (usize::from(qp % 6), i32::from(qp / 6));
        let want: Vec<i32> = (0..64)
            .map(|pos| {
                let ls = 16 * norm_adjust(m, pos / 8, pos % 8);
                if qp >= 36 { (c[pos] * ls) << (e - 6) } else { (c[pos] * ls + (1 << (5 - e))) >> (6 - e) }
            })
            .collect();
        prop_assert_eq!(scale8x8(&c, qp).to_vec(), want);
    }
}
