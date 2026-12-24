//! The SATD kernel against its definition: per 4x4 block, half the sum of absolute values of
//! H D H with H the 4x4 Hadamard matrix, for every block width and strides wider than it.

use avocet_core::kernels::satd::{satd, satd_vertical_first};
use proptest::prelude::*;

const H4: [[i32; 4]; 4] = [[1, 1, 1, 1], [1, 1, -1, -1], [1, -1, -1, 1], [1, -1, 1, -1]];

fn definition(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    let mut total = 0;
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            let d = |i: usize, j: usize| i32::from(a[(by + i) * sa + bx + j]) - i32::from(b[(by + i) * sb + bx + j]);
            let entry = |i: usize, j: usize| -> i32 {
                (0..4)
                    .map(|x| (0..4).map(|y| H4[i][x] * d(x, y) * H4[y][j]).sum::<i32>())
                    .sum()
            };
            let sum: u32 = (0..16).map(|k| entry(k / 4, k % 4).unsigned_abs()).sum();
            total += sum / 2;
        }
    }
    total
}

proptest! {
    #[test]
    fn satd_is_half_the_hadamard_sum(
        a in prop::collection::vec(any::<u8>(), 24 * 16),
        b in prop::collection::vec(any::<u8>(), 20 * 16),
        shape in 0usize..6,
    ) {
        let (w, h) = [(16, 16), (16, 8), (8, 16), (8, 8), (4, 4), (4, 8)][shape];
        prop_assert_eq!(satd(&a, 24, &b, 20, w, h), definition(&a, 24, &b, 20, w, h));
        prop_assert_eq!(satd_vertical_first(&a, 24, &b, 20, w, h), definition(&a, 24, &b, 20, w, h));
    }
}

#[test]
fn extreme_differences() {
    let (a, b) = ([255u8; 256], [0u8; 256]);
    assert_eq!(satd(&a, 16, &b, 16, 16, 16), definition(&a, 16, &b, 16, 16, 16));
    let checker: Vec<u8> = (0..256).map(|k| if (k / 16 + k) % 2 == 0 { 255 } else { 0 }).collect();
    assert_eq!(
        satd(&checker, 16, &b, 16, 16, 16),
        definition(&checker, 16, &b, 16, 16, 16)
    );
    for (x, y) in [(&a[..], &b[..]), (&b[..], &a[..]), (&checker[..], &b[..])] {
        assert_eq!(
            satd_vertical_first(x, 16, y, 16, 16, 16),
            definition(x, 16, y, 16, 16, 16)
        );
    }
}
