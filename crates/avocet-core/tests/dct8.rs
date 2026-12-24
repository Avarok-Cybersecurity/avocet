//! The 8x8 transform (8.5.13): the normative inverse against an independent evaluation of
//! Equations 8-358..8-406, the forward transform against its matrix, the 8x8 zig-zag scan
//! (Table 8-14), and the forward/quantise/scale/inverse loop within a bound.

use avocet_core::transform::{dct8, quant, scale, scan};
use proptest::prelude::*;

/// One application of 8-358..8-381 (rows) or 8-382..8-405 (columns) to d0..d7.
fn one_d(d: [i32; 8]) -> [i32; 8] {
    let e = [
        d[0] + d[4],
        -d[3] + d[5] - d[7] - (d[7] >> 1),
        d[0] - d[4],
        d[1] + d[7] - d[3] - (d[3] >> 1),
        (d[2] >> 1) - d[6],
        -d[1] + d[7] + d[5] + (d[5] >> 1),
        d[2] + (d[6] >> 1),
        d[3] + d[5] + d[1] + (d[1] >> 1),
    ];
    let f = [
        e[0] + e[6],
        e[1] + (e[7] >> 2),
        e[2] + e[4],
        e[3] + (e[5] >> 2),
        e[2] - e[4],
        (e[3] >> 2) - e[5],
        e[0] - e[6],
        e[7] - (e[1] >> 2),
    ];
    [
        f[0] + f[7],
        f[2] + f[5],
        f[4] + f[3],
        f[6] + f[1],
        f[6] - f[1],
        f[4] - f[3],
        f[2] - f[5],
        f[0] - f[7],
    ]
}

fn inverse_by_equations(d: &[i32; 64]) -> [i32; 64] {
    let mut g = [0i32; 64];
    for i in 0..8 {
        let row = one_d(core::array::from_fn(|j| d[8 * i + j]));
        g[8 * i..8 * i + 8].copy_from_slice(&row);
    }
    let mut r = [0i32; 64];
    for j in 0..8 {
        let m = one_d(core::array::from_fn(|i| g[8 * i + j]));
        for i in 0..8 {
            r[8 * i + j] = (m[i] + 32) >> 6; // 8-406
        }
    }
    r
}

/// The 8x8 core transform matrix (8 times the basis of the inverse).
const T8: [[i32; 8]; 8] = [
    [8, 8, 8, 8, 8, 8, 8, 8],
    [12, 10, 6, 3, -3, -6, -10, -12],
    [8, 4, -4, -8, -8, -4, 4, 8],
    [10, -3, -12, -6, 6, 12, 3, -10],
    [8, -8, -8, 8, 8, -8, -8, 8],
    [6, -12, 3, 10, -10, -3, 12, -6],
    [4, -8, 8, -4, -4, 8, -8, 4],
    [3, -6, 10, -12, 12, -10, 6, -3],
];

#[test]
fn matrix_is_the_basis_of_the_inverse() {
    // The inverse of a scaled unit coefficient is the corresponding basis vector.
    for (k, row) in T8.iter().enumerate() {
        let mut d = [0i32; 8];
        d[k] = 8;
        assert_eq!(one_d(d), *row, "basis {k}");
    }
    assert_eq!(dct8::FORWARD, T8);
}

fn forward_by_matrix(x: &[i32; 64]) -> [i32; 64] {
    core::array::from_fn(|k| {
        let (i, j) = (k / 8, k % 8);
        (0..8)
            .map(|a| (0..8).map(|b| T8[i][a] * x[8 * a + b] * T8[j][b]).sum::<i32>())
            .sum()
    })
}

fn block(v: Vec<i32>) -> [i32; 64] {
    v.try_into().expect("64 values")
}

proptest! {
    #[test]
    fn inverse_matches_equations(d in prop::collection::vec(-(1i32 << 15)..(1 << 15), 64)) {
        let d = block(d);
        prop_assert_eq!(dct8::inverse8x8(&d), inverse_by_equations(&d));
    }

    #[test]
    fn forward_matches_matrix(x in prop::collection::vec(-255i32..=255, 64)) {
        let x = block(x);
        prop_assert_eq!(dct8::forward8x8(&x), forward_by_matrix(&x));
    }

    /// Residual -> forward -> quantise -> scale -> inverse stays within a multiple of the
    /// quantiser step, Qstep(QP) = 2^((QP - 4) / 6), as for the 4x4 transform.
    #[test]
    fn roundtrip_bounded(x in prop::collection::vec(-255i32..=255, 64), qp in 1u8..=51) {
        let x = block(x);
        let levels = quant::quant8x8(&dct8::forward8x8(&x), qp, i32::MAX);
        let r = dct8::inverse8x8(&scale::scale8x8(&levels, qp));
        let step = 2f64.powf((f64::from(qp) - 4.0) / 6.0);
        let bound = (BOUND_PER_STEP * step).max(1.0).ceil() as i32;
        let err = x.iter().zip(&r).map(|(a, b)| (a - b).abs()).max().unwrap();
        prop_assert!(err <= bound, "qp {} error {} bound {}", qp, err, bound);
    }
}

/// The 4x4 bound (dct4.rs): two steps keep a margin and still catch a factor of two.
const BOUND_PER_STEP: f64 = 2.0;

#[test]
fn flat_block_is_exact() {
    for v in [-255, -1, 0, 1, 37, 255] {
        let x = [v; 64];
        let levels = quant::quant8x8(&dct8::forward8x8(&x), 1, i32::MAX);
        assert_eq!(dct8::inverse8x8(&scale::scale8x8(&levels, 1)), x, "flat {v}");
    }
}

#[test]
fn zigzag8x8_follows_table_8_14() {
    // Anchors copied from Table 8-14 (zig-zag): idx -> c_ij, raster 8 * i + j.
    let anchors = [
        (0, 0, 0),
        (1, 0, 1),
        (2, 1, 0),
        (3, 2, 0),
        (14, 0, 4),
        (15, 0, 5),
        (27, 0, 6),
    ];
    let more = [(35, 7, 0), (42, 1, 7), (48, 7, 2), (53, 3, 7), (62, 7, 6), (63, 7, 7)];
    for (idx, i, j) in anchors.into_iter().chain(more) {
        assert_eq!(scan::ZIGZAG8[idx], 8 * i + j, "idx {idx}");
    }
    let list: [i32; 64] = core::array::from_fn(|k| k as i32 * 3 - 70);
    assert_eq!(scan::scan8(&scan::unscan8(&list)), list);
}
