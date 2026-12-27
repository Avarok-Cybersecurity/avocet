//! The 8x8 transform path of the High profiles, block by block: residual, forward transform
//! and quantiser one way, scaling, the normative inverse (8.5.13) and construction the other.
//! Blocks are row-major `[_; 64]`, element `8 * i + j` being c_ij.
//!
//! An exception to the crate's layout: the portable kernel, elsewhere in `avocet-core`, is
//! here, and the SSE4.1 table compiles this same safe source again for its feature. AVX2 has
//! kernels of its own (`x86/avx2_dct8.rs`, `x86/avx2_idct8.rs`). A reference in `avocet-core`
//! would be a second copy of the whole transform. As most forms share this source, the kernel
//! tests compare them with the definitions (`avocet-core/tests/common/def8.rs`), not with the
//! portable form.
//!
//! Everything is `inline(always)` and written as loops, not closures: a function or closure
//! left outside a `#[target_feature]` caller would be compiled for the baseline CPU.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop, reason = "index loops over lanes, without closures")]

mod lanes;

use crate::{Quant8, Scale8};
use lanes::{Lanes, raster, rows, transpose};

/// The forward core matrix: 8 times the basis vectors of the inverse (row k is the inverse of
/// a coefficient 8 at frequency k). Its rows are orthogonal; their squared norms, the gain per
/// frequency, are folded into the quantiser's multipliers.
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

/// One-dimensional forward transform: y = FORWARD x, as even and odd butterflies, on eight
/// `Lanes` (eight transforms at once).
#[inline(always)]
fn forward_1d(x: [Lanes; 8]) -> [Lanes; 8] {
    let (a0, a1, a2, a3) = (x[0] + x[7], x[1] + x[6], x[2] + x[5], x[3] + x[4]);
    let (b0, b1, b2, b3) = (x[0] - x[7], x[1] - x[6], x[2] - x[5], x[3] - x[4]);
    let (s03, d03, s12, d12) = (a0 + a3, a0 - a3, a1 + a2, a1 - a2);
    [
        (s03 + s12) * 8,
        b0 * 12 + b1 * 10 + b2 * 6 + b3 * 3,
        d03 * 8 + d12 * 4,
        b0 * 10 - b1 * 3 - b2 * 12 - b3 * 6,
        (s03 - s12) * 8,
        b0 * 6 - b1 * 12 + b2 * 3 + b3 * 10,
        d03 * 4 - d12 * 8,
        b0 * 3 - b1 * 6 + b2 * 10 - b3 * 12,
    ]
}

/// W = FORWARD X FORWARD^T, computed as (FORWARD X) FORWARD^T: the columns first, all eight
/// at once with the rows as lanes, then the rows the same way after a transpose. Integer
/// matrix products are exact and associative (|W| < 2^21), so the order changes nothing.
#[inline(always)]
pub fn forward8x8(x: &[i32; 64]) -> [i32; 64] {
    let t = forward_1d(rows(x));
    raster(transpose(forward_1d(transpose(t))))
}

/// One-dimensional inverse of 8-358..8-381 on (d0, ..., d7), on eight `Lanes`.
#[inline(always)]
fn inverse_1d(d: [Lanes; 8]) -> [Lanes; 8] {
    let e0 = d[0] + d[4];
    let e1 = d[5] - d[3] - d[7] - (d[7] >> 1);
    let e2 = d[0] - d[4];
    let e3 = d[1] + d[7] - d[3] - (d[3] >> 1);
    let e4 = (d[2] >> 1) - d[6];
    let e5 = d[7] + d[5] + (d[5] >> 1) - d[1];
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
/// The row stage runs on the columns as lanes (one lane per row), the column stage on the
/// rows as lanes (one lane per column): the normative order, eight rows or columns at once.
#[inline(always)]
pub fn inverse8x8(d: &[i32; 64]) -> [i32; 64] {
    let g = transpose(inverse_1d(transpose(rows(d))));
    let m = inverse_1d(g);
    let mut r = raster(m);
    for k in 0..64 {
        r[k] = (r[k] + 32) >> 6;
    }
    r
}

/// The levels of `w`: `min((|W| x MF + f) >> qbits, cap)` with W's sign, in u32 x u32 -> u64
/// products (one widening multiply per lane).
#[inline(always)]
pub fn levels<const N: usize>(w: &[i32; N], mf: &[u32; N], f: u64, qbits: u32, cap: i32) -> [i32; N] {
    let mut out = [0; N];
    for k in 0..N {
        let mag = ((u64::from(w[k].unsigned_abs()) * u64::from(mf[k]) + f) >> qbits) as i64;
        let mag = if mag < cap as i64 { mag as i32 } else { cap };
        out[k] = if w[k] < 0 { -mag } else { mag };
    }
    out
}

/// 8.5.13.1: the scaled coefficients of a block of levels.
#[inline(always)]
pub fn scale(c: &[i32; 64], s: &Scale8) -> [i32; 64] {
    let mut d = [0; 64];
    // One branch per block, not per coefficient, so that each arm vectorises.
    if s.e >= 6 {
        let shift = s.e - 6;
        for k in 0..64 {
            d[k] = (c[k] * s.ls[k]) << shift;
        }
    } else {
        let (round, shift) = (1 << (5 - s.e), 6 - s.e);
        for k in 0..64 {
            d[k] = (c[k] * s.ls[k] + round) >> shift;
        }
    }
    d
}

/// The levels of the residual `src - pred`: the portable form of `Dct8QuantFn`.
#[inline(always)]
pub fn quant(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
    let mut x = [0; 64];
    for k in 0..64 {
        x[k] = src[k] as i32 - pred[k] as i32;
    }
    levels(&forward8x8(&x), q.mf, q.f, q.qbits, q.cap)
}

/// The samples constructed from `pred` and the levels `c`: the portable form of `Dct8ReconFn`.
#[inline(always)]
pub fn recon(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
    let r = inverse8x8(&scale(c, s));
    let mut u = [0; 64];
    for k in 0..64 {
        u[k] = (pred[k] as i32 + r[k]).clamp(0, 255) as u8;
    }
    u
}
