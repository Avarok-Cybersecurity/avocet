//! The 8x8 transform path: residual, forward transform and quantiser; scaling, inverse
//! transform and construction. Every form of the kernels but AVX2's is compiled
//! from one source (`avocet_simd::dct8`), so all are held here to the definitions
//! (`common::def8`), which share no code with it.

use super::common::{buffer, every_isa};
use crate::common::def8::{forward_by_matrix, inverse_by_equations, level, scale_by_equations};
use avocet_core::kernels::Kernels;
use avocet_core::transform::quant::{DeadZone, mf8, quant8};
use avocet_core::transform::scale::scale8;
use proptest::prelude::*;

/// The levels of `src - pred` by the matrix and the quantiser's definition.
fn quantised(src: &[u8; 64], pred: &[u8; 64], qp: u8, dz: DeadZone, cap: i32) -> [i32; 64] {
    let w = forward_by_matrix(&core::array::from_fn(|i| i32::from(src[i]) - i32::from(pred[i])));
    let (m, qbits) = (usize::from(qp % 6), 20 + u32::from(qp / 6));
    let divisor = match dz {
        DeadZone::Intra => 3,
        DeadZone::Inter => 6,
    };
    core::array::from_fn(|p| level(w[p], i64::from(mf8(m, p)), qbits, cap, divisor))
}

/// Construction from `levels` by the standard's equations.
fn construct(pred: &[u8; 64], levels: &[i32; 64], qp: u8) -> [u8; 64] {
    let r = inverse_by_equations(&scale_by_equations(levels, qp));
    core::array::from_fn(|i| (i32::from(pred[i]) + r[i]).clamp(0, 255) as u8)
}

/// Both kernels of `k` against the definitions, the second on the levels of the first.
pub fn check(name: &str, k: &Kernels, src: &[u8; 64], pred: &[u8; 64], qp: u8, dz: DeadZone, cap: i32) {
    let want = quantised(src, pred, qp, dz, cap);
    let got = (k.dct8_quant)(src, pred, &quant8(qp, dz, cap));
    assert_eq!(got, want, "{name} levels, qp {qp} {dz:?} cap {cap}");
    let got = (k.dct8_recon)(pred, &want, &scale8(qp));
    assert_eq!(
        got,
        construct(pred, &want, qp),
        "{name} samples, qp {qp} {dz:?} cap {cap}"
    );
}

fn block(v: &[u8]) -> [u8; 64] {
    v.try_into().expect("64 samples")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    #[test]
    fn dct8_equals_the_definition(
        a in buffer(64),
        b in buffer(64),
        qp in 0u8..=51,
        inter in any::<bool>(),
        cap in prop::sample::select(vec![2063, (1 << 15) - 1, 1, 15]),
    ) {
        let dz = if inter { DeadZone::Inter } else { DeadZone::Intra };
        for (name, k) in every_isa() {
            check(name, &k, &block(&a), &block(&b), qp, dz, cap);
        }
    }

    /// Levels no transform of an 8-bit residual gives, but a stream can hold.
    #[test]
    fn dct8_recon_of_any_levels(
        pred in buffer(64),
        levels in prop::collection::vec(prop_oneof![4 => -3i32..=3, 1 => -2063i32..=2063], 64),
        qp in 0u8..=51,
    ) {
        let pred = block(&pred);
        let levels: [i32; 64] = levels.try_into().expect("64 levels");
        for (name, k) in every_isa() {
            let got = (k.dct8_recon)(&pred, &levels, &scale8(qp));
            prop_assert_eq!(got, construct(&pred, &levels, qp), "{} qp {}", name, qp);
        }
    }
}

/// The residual whose sign follows each basis function: its coefficient, and the stages on the
/// way to it, are the largest there are (16-bit lanes hold them only just).
#[test]
#[cfg_attr(miri, ignore = "64 patterns by the definitions, too slow under Miri")]
fn dct8_of_the_largest_coefficients() {
    use avocet_simd::dct8::FORWARD;
    for basis in 0..64 {
        let up = |i: usize| (FORWARD[basis / 8][i / 8] > 0) == (FORWARD[basis % 8][i % 8] > 0);
        let a: [u8; 64] = core::array::from_fn(|i| if up(i) { 255 } else { 0 });
        let b = a.map(|v| 255 - v);
        for (name, k) in every_isa() {
            for (qp, cap) in [(0, 2063), (0, (1 << 15) - 1), (5, 2063), (30, 2063), (51, 2063)] {
                check(name, &k, &a, &b, qp, DeadZone::Intra, cap);
                check(name, &k, &b, &a, qp, DeadZone::Inter, cap);
            }
        }
    }
}
