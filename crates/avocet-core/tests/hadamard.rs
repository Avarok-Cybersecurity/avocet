//! DC transforms (8.5.10, 8.5.11.1): the inverse against Equation 8-320 / 8-324 evaluated
//! as matrix products, and forward-then-inverse returning the input scaled.

use avocet_core::transform::hadamard;
use proptest::prelude::*;

const H4: [[i32; 4]; 4] = [[1, 1, 1, 1], [1, 1, -1, -1], [1, -1, -1, 1], [1, -1, 1, -1]];

fn h_c_h(c: &[i32; 16]) -> [i32; 16] {
    core::array::from_fn(|k| {
        let (i, j) = (k / 4, k % 4);
        (0..4)
            .map(|a| (0..4).map(|b| H4[i][a] * c[4 * a + b] * H4[b][j]).sum::<i32>())
            .sum()
    })
}

proptest! {
    #[test]
    fn inverse_luma_dc_is_8_320(c in prop::array::uniform16(-4096i32..4096)) {
        prop_assert_eq!(hadamard::inverse_luma_dc(&c), h_c_h(&c));
    }

    /// H (H D H / 2) H = 8 D whenever the forward step's halving is exact, which it is when
    /// the 16 inputs have an even sum (every entry of H D H has the parity of that sum).
    #[test]
    fn dc_roundtrip(mut dc in prop::array::uniform16(-4080i32..=4080)) {
        if dc.iter().sum::<i32>() % 2 != 0 {
            dc[0] += if dc[0] > 0 { -1 } else { 1 };
        }
        let back = hadamard::inverse_luma_dc(&hadamard::forward_luma_dc(&dc));
        prop_assert_eq!(back, dc.map(|v| 8 * v));
    }

    #[test]
    fn chroma_dc_roundtrip(c in prop::array::uniform4(-4080i32..=4080)) {
        // 8-324: f = [[1,1],[1,-1]] c [[1,1],[1,-1]]; applying it twice gives 4c.
        let f = hadamard::chroma_dc(&c);
        let direct = [c[0] + c[1] + c[2] + c[3], c[0] - c[1] + c[2] - c[3], c[0] + c[1] - c[2] - c[3], c[0] - c[1] - c[2] + c[3]];
        prop_assert_eq!(f, direct);
        prop_assert_eq!(hadamard::chroma_dc(&f), c.map(|v| 4 * v));
    }
}
