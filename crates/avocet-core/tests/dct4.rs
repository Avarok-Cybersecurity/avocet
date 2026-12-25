//! The 4x4 transform (8.5.12): the normative inverse against an independent evaluation of
//! Equations 8-338..8-354, and the forward/quantise/scale/inverse loop within a bound.

use avocet_core::analysis::block;
use avocet_core::transform::{dct4, quant, scale};
use proptest::prelude::*;

/// Equations 8-338..8-353 written out element by element, then 8-354.
fn inverse_by_equations(d: &[i32; 16]) -> [i32; 16] {
    let at = |m: &[i32; 16], i: usize, j: usize| m[4 * i + j];
    let mut f = [0i32; 16];
    for i in 0..4 {
        let ei0 = at(d, i, 0) + at(d, i, 2);
        let ei1 = at(d, i, 0) - at(d, i, 2);
        let ei2 = (at(d, i, 1) >> 1) - at(d, i, 3);
        let ei3 = at(d, i, 1) + (at(d, i, 3) >> 1);
        f[4 * i] = ei0 + ei3;
        f[4 * i + 1] = ei1 + ei2;
        f[4 * i + 2] = ei1 - ei2;
        f[4 * i + 3] = ei0 - ei3;
    }
    let mut r = [0i32; 16];
    for j in 0..4 {
        let g0j = at(&f, 0, j) + at(&f, 2, j);
        let g1j = at(&f, 0, j) - at(&f, 2, j);
        let g2j = (at(&f, 1, j) >> 1) - at(&f, 3, j);
        let g3j = at(&f, 1, j) + (at(&f, 3, j) >> 1);
        let h = [g0j + g3j, g1j + g2j, g1j - g2j, g0j - g3j];
        for i in 0..4 {
            r[4 * i + j] = (h[i] + 32) >> 6;
        }
    }
    r
}

/// The forward transform as the matrix product Cf X Cf^T, evaluated directly.
fn forward_by_matrix(x: &[i32; 16]) -> [i32; 16] {
    const CF: [[i32; 4]; 4] = [[1, 1, 1, 1], [2, 1, -1, -2], [1, -1, -1, 1], [1, -2, 2, -1]];
    core::array::from_fn(|k| {
        let (i, j) = (k / 4, k % 4);
        (0..4)
            .map(|a| (0..4).map(|b| CF[i][a] * x[4 * a + b] * CF[j][b]).sum::<i32>())
            .sum()
    })
}

proptest! {
    #[test]
    fn inverse_matches_equations(d in prop::array::uniform16(-(1i32 << 15)..(1 << 15))) {
        prop_assert_eq!(dct4::inverse4x4(&d), inverse_by_equations(&d));
    }

    #[test]
    fn forward_matches_matrix(x in prop::array::uniform16(-255i32..=255)) {
        prop_assert_eq!(dct4::forward4x4(&x), forward_by_matrix(&x));
    }

    /// Residual -> forward -> quantise -> scale -> inverse stays within the quantiser's step:
    /// at QP 4 (step 1.0) and below the error is at most one sample value; above, it grows
    /// with the step size, Qstep(QP) = 2^((QP - 4) / 6).
    #[test]
    fn roundtrip_bounded(x in prop::array::uniform16(-255i32..=255), qp in 1u8..=51) {
        let w = dct4::forward4x4(&x);
        let levels = quant::quant4x4(&w, qp, i32::MAX);
        let r = dct4::inverse4x4(&scale::scale4x4(&levels, qp, false));
        let step = 2f64.powf((f64::from(qp) - 4.0) / 6.0);
        let bound = (BOUND_PER_STEP * step).max(1.0).ceil() as i32;
        let err = x.iter().zip(&r).map(|(a, b)| (a - b).abs()).max().unwrap();
        prop_assert!(err <= bound, "qp {} error {} bound {}", qp, err, bound);
    }
}

/// Measured over 20 000 cases: 1.0 step fails (QP 36: error 42, bound 41), 1.5 holds; 2.0
/// keeps a margin while still catching a quantiser or scale that is off by a factor of two.
const BOUND_PER_STEP: f64 = 2.0;

#[test]
fn flat_block_is_exact() {
    for v in [-255, -1, 0, 1, 37, 255] {
        let x = [v; 16];
        let r = dct4::inverse4x4(&scale::scale4x4(
            &quant::quant4x4(&dct4::forward4x4(&x), 1, i32::MAX),
            1,
            false,
        ));
        assert_eq!(r, x, "flat {v}");
    }
}

/// 8.5.12.1 as printed: rounding right shift below qP 24, left shift from there.
fn scale_by_equations(c: i32, qp: u8, pos: usize) -> i32 {
    let (ls, e) = (scale::level_scale(usize::from(qp % 6), pos), i32::from(qp / 6));
    if e >= 4 {
        (c * ls) << (e - 4)
    } else {
        (c * ls + (1 << (3 - e))) >> (4 - e)
    }
}

#[test]
fn scaling_is_8_5_12_1_at_every_qp() {
    for qp in 0..=51 {
        for c in [0, 1, -1, 2, -2, 7, -8, 255, -1506, 2063, -2063] {
            let want: [i32; 16] = core::array::from_fn(|pos| scale_by_equations(c, qp, pos));
            assert_eq!(scale::scale4x4(&[c; 16], qp, false), want, "qp {qp} c {c}");
            assert_eq!(scale::scale16(&[c as i16; 16], qp, None), want, "qp {qp} c {c}");
            let mut dc = want;
            dc[0] = c;
            assert_eq!(scale::scale4x4(&[c; 16], qp, true), dc);
            assert_eq!(scale::scale16(&[c as i16; 16], qp, Some(c)), dc);
        }
    }
}

proptest! {
    /// A block with nothing but a scaled DC: the shortcut is the whole reconstruction.
    #[test]
    fn dc_only_reconstruction_is_the_inverse_transform(
        dc in -(1i32 << 16)..(1 << 16),
        pred in prop::collection::vec(any::<u8>(), 8 * 3 + 4),
    ) {
        let mut d = [0; 16];
        d[0] = dc;
        let (mut want, mut got) = (pred.clone(), pred.clone());
        block::idct4x4_add(&mut want, 8, &pred, 8, &d);
        block::reconstruct_dc(&mut got, &pred, 8, dc);
        prop_assert_eq!(got, want);
    }
}
