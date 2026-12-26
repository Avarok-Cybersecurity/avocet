//! The hand-written simd128 kernels against the portable ones they replace in the wasm build
//! (WP9 round 3). Compiled only for wasm32 with simd128; run with
//! `RUSTFLAGS="-C target-feature=+simd128" cargo test -p avocet-core --test simd128
//! --target wasm32-wasip1` and wasmtime as the runner. The portable kernels are themselves
//! tested against the definitions (`sad.rs`, `satd.rs`, `cost.rs`'s users).
#![cfg(all(target_arch = "wasm32", target_feature = "simd128"))]

use avocet_core::analysis::cost::satd4x4;
use avocet_core::kernels::halve::halve_portable;
use avocet_core::kernels::sad::sad_portable;
use avocet_core::kernels::satd::satd_portable;
use avocet_core::kernels::simd128;
use avocet_core::transform::quant::{DeadZone, quant4x4_dz_portable};
use proptest::prelude::*;

/// Inputs that reach the extremes: random, all 0 or all 255 per block.
fn samples(len: usize) -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        6 => prop::collection::vec(any::<u8>(), len),
        1 => Just(vec![0u8; len]),
        1 => Just(vec![255u8; len]),
        1 => prop::collection::vec(prop_oneof![Just(0u8), Just(255u8)], len),
    ]
}

proptest! {
    #[test]
    fn sad16_equals_the_portable_kernel(a in samples(24 * 16), b in samples(20 * 16), h in prop_oneof![Just(8usize), Just(16)]) {
        prop_assert_eq!(simd128::sad16(&a, 24, &b, 20, h), sad_portable::<16>(&a, 24, &b, 20, h));
    }

    #[test]
    fn satd_equals_the_portable_kernel(a in samples(24 * 16), b in samples(20 * 16), shape in 0usize..5) {
        let (w, h) = [(16, 16), (16, 8), (8, 16), (8, 8), (8, 4)][shape];
        prop_assert_eq!(simd128::satd(&a, 24, &b, 20, w, h), satd_portable(&a, 24, &b, 20, w, h));
    }

    #[test]
    fn satd4x4_equals_the_scalar_one(s in samples(16), p in samples(16)) {
        let (s, p): ([u8; 16], [u8; 16]) = (s.try_into().unwrap(), p.try_into().unwrap());
        let diff = core::array::from_fn(|k| i32::from(s[k]) - i32::from(p[k]));
        prop_assert_eq!(simd128::satd4x4(&s, &p), satd4x4(&diff));
    }

    /// WP9 round 4: the u32-lane quantiser equals the u64 one wherever it accepts a block
    /// (every coefficient a 4x4 transform of 8-bit residuals can give), and declines the rest.
    #[test]
    fn quant4x4_equals_the_portable_one(
        w in prop::collection::vec(prop_oneof![4 => -9180i32..=9180, 1 => -400_000i32..=400_000, 1 => Just(0)], 16),
        qp in 0u8..=51,
        max in prop_oneof![Just(2063i32), Just(1 << 15)],
        inter: bool,
    ) {
        let w: [i32; 16] = w.try_into().unwrap();
        let dz = if inter { DeadZone::Inter } else { DeadZone::Intra };
        let want = quant4x4_dz_portable(&w, qp, max, dz);
        match simd128::quant4x4(&w, qp, max, dz) {
            Some(got) => prop_assert_eq!(got, want),
            None => prop_assert!(w.iter().any(|v| v.unsigned_abs() > simd128::QUANT_U32_LIMIT)),
        }
        prop_assert!(simd128::quant4x4(&w, qp, max, dz).is_some() || w.iter().any(|v| v.unsigned_abs() > 9180));
    }

    /// Every width from 1 past two 16-wide steps (the rest of a row is the portable loop).
    #[test]
    fn halve_equals_the_portable_kernel(src in samples(10 * 162), w in 1usize..=80, h in 1usize..=5) {
        let (mut got, mut want) = (vec![7u8; h * w], vec![7u8; h * w]);
        simd128::halve(&mut got, w, &src, 2 * w + 1, w, h);
        halve_portable(&mut want, w, &src, 2 * w + 1, w, h);
        prop_assert_eq!(got, want);
    }
}
