//! The 4x4 core transform: the encoder's forward transform and the normative inverse
//! (8.5.12.2), including the final (h + 32) >> 6.

/// Forward core transform W = Cf X Cf^T with Cf rows (1 1 1 1), (2 1 -1 -2), (1 -1 -1 1),
/// (1 -2 2 -1). Its scaling is folded into the quantiser (`quant`).
pub fn forward4x4(x: &[i32; 16]) -> [i32; 16] {
    let mut t = [0i32; 16];
    for i in 0..4 {
        let r = &x[4 * i..4 * i + 4];
        let (s03, d03, s12, d12) = (r[0] + r[3], r[0] - r[3], r[1] + r[2], r[1] - r[2]);
        t[4 * i] = s03 + s12;
        t[4 * i + 1] = 2 * d03 + d12;
        t[4 * i + 2] = s03 - s12;
        t[4 * i + 3] = d03 - 2 * d12;
    }
    let mut w = [0i32; 16];
    for j in 0..4 {
        let c = [t[j], t[4 + j], t[8 + j], t[12 + j]];
        let (s03, d03, s12, d12) = (c[0] + c[3], c[0] - c[3], c[1] + c[2], c[1] - c[2]);
        w[j] = s03 + s12;
        w[4 + j] = 2 * d03 + d12;
        w[8 + j] = s03 - s12;
        w[12 + j] = d03 - 2 * d12;
    }
    w
}

/// One-dimensional inverse of 8-338..8-345 on (d0, d1, d2, d3).
fn inverse_1d(d: [i32; 4]) -> [i32; 4] {
    let e0 = d[0] + d[2];
    let e1 = d[0] - d[2];
    let e2 = (d[1] >> 1) - d[3];
    let e3 = d[1] + (d[3] >> 1);
    [e0 + e3, e1 + e2, e1 - e2, e0 - e3]
}

/// Residual r from scaled coefficients d: rows, then columns, then (h + 32) >> 6 (8-354).
pub fn inverse4x4(d: &[i32; 16]) -> [i32; 16] {
    let mut f = [0i32; 16];
    for i in 0..4 {
        let row = inverse_1d([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]);
        f[4 * i..4 * i + 4].copy_from_slice(&row);
    }
    let mut r = [0i32; 16];
    for j in 0..4 {
        let h = inverse_1d([f[j], f[4 + j], f[8 + j], f[12 + j]]);
        for i in 0..4 {
            r[4 * i + j] = (h[i] + 32) >> 6;
        }
    }
    r
}
