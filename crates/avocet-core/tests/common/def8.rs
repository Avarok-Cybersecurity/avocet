//! The 8x8 transform path as the standard and the quantiser define it, one coefficient or one
//! row at a time. It shares no code with `avocet_simd::dct8`, which every form of the kernels
//! is compiled from, so the tests hold those to it.

/// One application of 8-358..8-381 (rows) or 8-382..8-405 (columns) to d0..d7.
pub fn one_d(d: [i32; 8]) -> [i32; 8] {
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

pub fn inverse_by_equations(d: &[i32; 64]) -> [i32; 64] {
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
pub const T8: [[i32; 8]; 8] = [
    [8, 8, 8, 8, 8, 8, 8, 8],
    [12, 10, 6, 3, -3, -6, -10, -12],
    [8, 4, -4, -8, -8, -4, 4, 8],
    [10, -3, -12, -6, 6, 12, 3, -10],
    [8, -8, -8, 8, 8, -8, -8, 8],
    [6, -12, 3, 10, -10, -3, 12, -6],
    [4, -8, 8, -4, -4, 8, -8, 4],
    [3, -6, 10, -12, 12, -10, 6, -3],
];

/// W = T8 X T8^T, element by element.
pub fn forward_by_matrix(x: &[i32; 64]) -> [i32; 64] {
    core::array::from_fn(|k| {
        let (i, j) = (k / 8, k % 8);
        (0..8)
            .map(|a| (0..8).map(|b| T8[i][a] * x[8 * a + b] * T8[j][b]).sum::<i32>())
            .sum()
    })
}

/// The quantiser: `min((|W| x MF + f) >> qbits, max_level)` with W's sign and f = 2^qbits /
/// `divisor`.
pub fn level(w: i32, mf: i64, qbits: u32, max_level: i32, divisor: i64) -> i32 {
    let f = (1i64 << qbits) / divisor;
    let mag = ((i64::from(w.unsigned_abs()) * mf + f) >> qbits).min(i64::from(max_level)) as i32;
    if w < 0 { -mag } else { mag }
}

/// normAdjust8x8 (8-318).
const V: [[i32; 6]; 6] = [
    [20, 18, 32, 19, 25, 24],
    [22, 19, 35, 21, 28, 26],
    [26, 23, 42, 24, 33, 31],
    [28, 25, 45, 26, 35, 33],
    [32, 28, 51, 30, 40, 38],
    [36, 32, 58, 34, 46, 43],
];

pub fn norm_adjust8(m: usize, i: usize, j: usize) -> i32 {
    let col = match (i % 4, j % 4, i % 2, j % 2) {
        (0, 0, _, _) => 0,
        (_, _, 1, 1) => 1,
        (2, 2, _, _) => 2,
        (0, _, _, 1) | (_, 0, 1, _) => 3,
        (0, 2, _, _) | (2, 0, _, _) => 4,
        _ => 5,
    };
    V[m][col]
}

/// The scaling of a flat matrix (weightScale8x8 = 16): Equations 8-356 and 8-357.
pub fn scale_by_equations(c: &[i32; 64], qp: u8) -> [i32; 64] {
    let (m, e) = (usize::from(qp % 6), i32::from(qp / 6));
    core::array::from_fn(|pos| {
        let ls = 16 * norm_adjust8(m, pos / 8, pos % 8);
        if qp >= 36 {
            (c[pos] * ls) << (e - 6)
        } else {
            (c[pos] * ls + (1 << (5 - e))) >> (6 - e)
        }
    })
}
