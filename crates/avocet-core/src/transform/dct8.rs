//! The 8x8 transform of the High profiles: the encoder's forward transform and the normative
//! inverse (8.5.13.2), including the final (m + 32) >> 6. Blocks are row-major `[i32; 64]`,
//! element `8 * i + j` being c_ij.

/// The forward core matrix: 8 times the basis vectors of the inverse (row k is the inverse of
/// a coefficient 8 at frequency k). Its rows are orthogonal; their squared norms, the gain per
/// frequency, are folded into the quantiser (`quant::quant8x8`).
pub const FORWARD: [[i32; 8]; 8] = [
    [8, 8, 8, 8, 8, 8, 8, 8],
    [12, 10, 6, 3, -3, -6, -10, -12],
    [8, 4, -4, -8, -8, -4, 4, 8],
    [10, -3, -12, -6, 6, 12, 3, -10],
    [8, -8, -8, 8, 8, -8, -8, 8],
    [6, -12, 3, 10, -10, -3, 12, -6],
    [4, -8, 8, -4, -4, 8, -8, 4],
    [3, -6, 10, -12, 12, -10, 6, -3],
];

/// One-dimensional forward transform: y = FORWARD x, as even and odd butterflies.
#[inline]
fn forward_1d(x: [i32; 8]) -> [i32; 8] {
    let (a0, a1, a2, a3) = (x[0] + x[7], x[1] + x[6], x[2] + x[5], x[3] + x[4]);
    let (b0, b1, b2, b3) = (x[0] - x[7], x[1] - x[6], x[2] - x[5], x[3] - x[4]);
    let (s03, d03, s12, d12) = (a0 + a3, a0 - a3, a1 + a2, a1 - a2);
    [
        8 * (s03 + s12),
        12 * b0 + 10 * b1 + 6 * b2 + 3 * b3,
        8 * d03 + 4 * d12,
        10 * b0 - 3 * b1 - 12 * b2 - 6 * b3,
        8 * (s03 - s12),
        6 * b0 - 12 * b1 + 3 * b2 + 10 * b3,
        4 * d03 - 8 * d12,
        3 * b0 - 6 * b1 + 10 * b2 - 12 * b3,
    ]
}

/// W = FORWARD X FORWARD^T.
pub fn forward8x8(x: &[i32; 64]) -> [i32; 64] {
    let mut t = [0i32; 64];
    for i in 0..8 {
        let row = forward_1d(core::array::from_fn(|j| x[8 * i + j]));
        t[8 * i..8 * i + 8].copy_from_slice(&row);
    }
    let mut w = [0i32; 64];
    for j in 0..8 {
        let col = forward_1d(core::array::from_fn(|i| t[8 * i + j]));
        for i in 0..8 {
            w[8 * i + j] = col[i];
        }
    }
    w
}

/// One-dimensional inverse of 8-358..8-381 on (d0, ..., d7).
#[inline]
fn inverse_1d(d: [i32; 8]) -> [i32; 8] {
    let e0 = d[0] + d[4];
    let e1 = -d[3] + d[5] - d[7] - (d[7] >> 1);
    let e2 = d[0] - d[4];
    let e3 = d[1] + d[7] - d[3] - (d[3] >> 1);
    let e4 = (d[2] >> 1) - d[6];
    let e5 = -d[1] + d[7] + d[5] + (d[5] >> 1);
    let e6 = d[2] + (d[6] >> 1);
    let e7 = d[3] + d[5] + d[1] + (d[1] >> 1);
    let f0 = e0 + e6;
    let f1 = e1 + (e7 >> 2);
    let f2 = e2 + e4;
    let f3 = e3 + (e5 >> 2);
    let f4 = e2 - e4;
    let f5 = (e3 >> 2) - e5;
    let f6 = e0 - e6;
    let f7 = e7 - (e1 >> 2);
    [f0 + f7, f2 + f5, f4 + f3, f6 + f1, f6 - f1, f4 - f3, f2 - f5, f0 - f7]
}

/// Residual r from scaled coefficients d: rows, then columns, then (m + 32) >> 6 (8-406).
pub fn inverse8x8(d: &[i32; 64]) -> [i32; 64] {
    let mut g = [0i32; 64];
    for i in 0..8 {
        let row = inverse_1d(core::array::from_fn(|j| d[8 * i + j]));
        g[8 * i..8 * i + 8].copy_from_slice(&row);
    }
    let mut r = [0i32; 64];
    for j in 0..8 {
        let m = inverse_1d(core::array::from_fn(|i| g[8 * i + j]));
        for i in 0..8 {
            r[8 * i + j] = (m[i] + 32) >> 6;
        }
    }
    r
}
