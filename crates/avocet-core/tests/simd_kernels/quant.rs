//! Residual, forward 4x4 transform and quantisation of an 8x8 region (four blocks).

use super::common::{buffer, every_isa, reference};
use avocet_core::transform::dct4::forward4x4;
use avocet_core::transform::quant::{DeadZone, quant4, quant4x4_dz_portable};
use proptest::prelude::*;

/// The encoder's two caps, and two small ones: 8-bit residuals never reach 2063 in a 4x4
/// block, so only a small cap shows a kernel honours it.
const CAPS: [i32; 4] = [2063, (1 << 15) - 1, 1, 15];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn sub_quant8x8_equals_portable(
        a in buffer(64 * 10),
        b in buffer(64 * 10),
        (sa, sb) in (8usize..64, 8usize..64),
        (oa, ob) in (0usize..32, 0usize..32),
        qp in 0u8..=51,
        inter in any::<bool>(),
        cap in 0usize..4,
    ) {
        let dz = if inter { DeadZone::Inter } else { DeadZone::Intra };
        let q = quant4(qp, dz, CAPS[cap]);
        let r = reference();
        for (name, k) in every_isa() {
            prop_assert_eq!(
                (k.sub_quant8x8)(&a[oa..], sa, &b[ob..], sb, &q),
                (r.sub_quant8x8)(&a[oa..], sa, &b[ob..], sb, &q),
                "{} qp {}", name, qp
            );
        }
    }
}

#[test]
fn portable_is_forward4x4_then_quant4x4() {
    // The reference itself: each block is the core path's transform and quantiser.
    let a: Vec<u8> = (0..64).map(|i| (i * 37 % 256) as u8).collect();
    let b: Vec<u8> = (0..64).map(|i| (255 - i * 11 % 256) as u8).collect();
    for qp in [0, 12, 28, 51] {
        let q = quant4(qp, DeadZone::Inter, 2063);
        let (levels, dc) = (reference().sub_quant8x8)(&a, 8, &b, 8, &q);
        for blk in 0..4 {
            let (x, y) = (4 * (blk % 2), 4 * (blk / 2));
            let res = core::array::from_fn(|k| {
                i32::from(a[(y + k / 4) * 8 + x + k % 4]) - i32::from(b[(y + k / 4) * 8 + x + k % 4])
            });
            let w = forward4x4(&res);
            assert_eq!(levels[blk], quant4x4_dz_portable(&w, qp, 2063, DeadZone::Inter));
            assert_eq!(dc[blk], w[0]);
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "exhaustive, too slow under Miri; the exact-fit tests run there")]
fn largest_residuals_at_every_qp() {
    // 255 against 0 in a checkerboard: the largest coefficients a 4x4 transform makes.
    let a: Vec<u8> = (0..64)
        .map(|i| if (i % 8 + i / 8) % 2 == 0 { 255 } else { 0 })
        .collect();
    let b: Vec<u8> = a.iter().map(|&v| 255 - v).collect();
    let r = reference();
    for (name, k) in every_isa() {
        for qp in 0..=51 {
            for dz in [DeadZone::Intra, DeadZone::Inter] {
                for cap in CAPS {
                    let q = quant4(qp, dz, cap);
                    for (x, y) in [(&a, &b), (&b, &a)] {
                        assert_eq!(
                            (k.sub_quant8x8)(x, 8, y, 8, &q),
                            (r.sub_quant8x8)(x, 8, y, 8, &q),
                            "{name} {qp}"
                        );
                    }
                }
            }
        }
    }
}
