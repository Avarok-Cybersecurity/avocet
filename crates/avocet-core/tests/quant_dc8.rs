//! The 8x8 and DC quantisers against their definition, `min((|W| x MF + f) >> qbits,
//! max_level)` with W's sign and f = 2^qbits / 3 (intra) or / 6 (inter), over the whole range
//! their transforms produce from 8-bit residuals, every QP, and coefficients far beyond it.

use avocet_core::transform::quant::{self, DeadZone};
use proptest::prelude::*;

fn by_definition(w: i32, mf: i64, qbits: u32, max_level: i32, divisor: i64) -> i32 {
    let f = (1i64 << qbits) / divisor;
    let mag = ((i64::from(w.unsigned_abs()) * mf + f) >> qbits).min(i64::from(max_level)) as i32;
    if w < 0 { -mag } else { mag }
}

/// The largest |W| of the 8x8 forward transform of 8-bit residuals: 255 x 64 x 64.
const W8: i32 = 255 * 64 * 64;
/// The largest |W| of the luma DC transform of sixteen 4x4 DCs (each at most 255 x 16), halved.
const WDC: i32 = 255 * 16 * 16 * 16 / 2;

fn coef(range: i32) -> impl Strategy<Value = i32> {
    prop_oneof![
        -range..=range,
        // Around the first levels, which a uniform draw over the range hardly gives: at QP 0
        // level 1 starts at |W| 4 (DC) and 84 (8x8).
        -256..=256,
        -4096..=4096,
        -(1 << 30)..=(1 << 30),
        Just(range),
        Just(-range),
        Just(0)
    ]
}

fn max_level() -> impl Strategy<Value = i32> {
    prop_oneof![Just(2063), Just(i32::MAX), 0..=4096]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn quant8x8_is_its_definition(w in prop::collection::vec(coef(W8), 64), qp in 0u8..=51, cap in max_level(), inter in any::<bool>()) {
        let w: [i32; 64] = w.try_into().expect("64");
        let (m, qbits) = (usize::from(qp % 6), 20 + u32::from(qp / 6));
        let (dz, divisor) = if inter { (DeadZone::Inter, 6) } else { (DeadZone::Intra, 3) };
        let level = |p: usize, divisor| by_definition(w[p], i64::from(quant::mf8(m, p)), qbits, cap, divisor);
        prop_assert_eq!(quant::quant8x8_dz(&w, qp, cap, dz), core::array::from_fn(|p| level(p, divisor)));
        prop_assert_eq!(quant::quant8x8(&w, qp, cap), core::array::from_fn(|p| level(p, 3)));
    }

    #[test]
    fn dc_quantisers_are_their_definition(w in prop::collection::vec(coef(WDC), 16), qp in 0u8..=51, cap in max_level(), inter in any::<bool>()) {
        let w: [i32; 16] = w.try_into().expect("16");
        let (m, qbits) = (usize::from(qp % 6), 16 + u32::from(qp / 6));
        let mf = i64::from(quant::MF[m][0]);
        let want: [i32; 16] = core::array::from_fn(|p| by_definition(w[p], mf, qbits, cap, 3));
        prop_assert_eq!(quant::quant_luma_dc(&w, qp, cap), want);
        let c: [i32; 4] = core::array::from_fn(|p| w[p]);
        let (dz, divisor) = if inter { (DeadZone::Inter, 6) } else { (DeadZone::Intra, 3) };
        let want: [i32; 4] = core::array::from_fn(|p| by_definition(c[p], mf, qbits, cap, divisor));
        prop_assert_eq!(quant::quant_chroma_dc_dz(&c, qp, cap, dz), want);
        let want: [i32; 4] = core::array::from_fn(|p| by_definition(c[p], mf, qbits, cap, 3));
        prop_assert_eq!(quant::quant_chroma_dc(&c, qp, cap), want);
    }
}
