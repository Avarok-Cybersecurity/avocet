//! The sum of absolute 8x8 Hadamard coefficients of a macroblock's residual.

use super::common::{buffer, every_isa, reference};
use proptest::prelude::*;

fn check(src: &[u8; 256], pred: &[u8; 256]) {
    let want = (reference().hadamard8_sum)(src, pred);
    for (name, k) in every_isa() {
        assert_eq!((k.hadamard8_sum)(src, pred), want, "{name}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn hadamard8_sum_equals_portable(px in buffer(512)) {
        check(px[..256].try_into().expect("256 samples"), px[256..].try_into().expect("256 samples"));
    }
}

/// The largest coefficients: residuals of ±255 in the sign pattern of each basis function, a
/// different one in each 8x8 block, so that one coefficient takes the whole of a block's sum.
/// Miri runs this one.
#[test]
fn exact_hadamard8_sum() {
    for first in 0..64 {
        let up = |i: usize| {
            let (r, c) = (i / 16, i % 16);
            let uv = (first + 17 * (r / 8) + 5 * (c / 8)) % 64;
            ((uv / 8) & (r % 8)).count_ones() + ((uv % 8) & (c % 8)).count_ones()
        };
        let src: [u8; 256] = core::array::from_fn(|i| if up(i) % 2 == 0 { 255 } else { 0 });
        let pred = src.map(|v| 255 - v);
        assert_eq!((reference().hadamard8_sum)(&src, &pred), 4 * 64 * 255);
        check(&src, &pred);
        check(&src, &[0; 256]);
        check(&[0; 256], &src);
    }
}
