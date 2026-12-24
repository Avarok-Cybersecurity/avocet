//! Reconstruction: inverse 4x4 transform of scaled coefficients plus prediction, clipped.

use super::common::{buffer, every_isa, reference};
use proptest::prelude::*;

/// Scaled coefficients: small (most blocks), any of a conforming stream's range, or extreme.
fn coeffs() -> impl Strategy<Value = [i32; 16]> {
    let one =
        prop_oneof![6 => -64i32..64, 3 => -(1i32 << 16)..(1 << 16), 1 => Just((1 << 24) - 1), 1 => Just(-(1 << 24))];
    prop::array::uniform16(one)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    #[test]
    fn idct4x4_add_equals_portable(
        pred in buffer(64 * 4 + 32),
        d in coeffs(),
        (ps, ds) in (4usize..64, 4usize..64),
        (op, od) in (0usize..32, 0usize..32),
    ) {
        let r = reference();
        for (name, k) in every_isa() {
            let (mut got, mut want) = (vec![9u8; 64 * 4 + 32], vec![9u8; 64 * 4 + 32]);
            (k.idct4x4_add)(&mut got[od..], ds, &pred[op..], ps, &d);
            (r.idct4x4_add)(&mut want[od..], ds, &pred[op..], ps, &d);
            prop_assert_eq!(got, want, "{}", name);
        }
    }
}
