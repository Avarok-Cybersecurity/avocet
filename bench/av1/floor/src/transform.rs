//! 2-D transforms (7.13.3) over `V16`, square sizes 4 to 32.
//!
//! A call works on as many blocks as fill sixteen lanes: four 4x4, two 8x8, one 16x16, and 32x32
//! in two passes. Coefficients are stored transposed (index = column x size + row): both directions
//! then need one transposition instead of two, and the scan tables are transposed once to match.
//!
//! The forward transforms are not normative. Their scale is the one the inverse undoes: 8 times the
//! orthonormal coefficient, 4 times for 32x32.

use crate::generated::*;
use crate::lanes::{V16, dot4, transpose4, transpose8, transpose16};

/// A 1-D transform's kind: rows and columns choose separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dct,
    Adst,
}

/// SINPI_1_9 to SINPI_4_9.
const SINPI: [i16; 4] = [1321, 2482, 3344, 3803];

/// The inverse ADST4 (7.13.2.6) as the matrix its steps multiply out to.
#[inline(always)]
fn iadst4(x: [V16; 4]) -> [V16; 4] {
    let [a, b, c, d] = SINPI;
    [
        dot4(x, [a, c, d, b]),
        dot4(x, [b, c, -a, -d]),
        dot4(x, [c, 0, -c, c]),
        dot4(x, [d, -c, b, -a]),
    ]
}

#[inline(always)]
fn fadst4(x: [V16; 4]) -> [V16; 4] {
    let [a, b, c, d] = SINPI;
    [
        dot4(x, [a, b, c, d]),
        dot4(x, [c, c, 0, -c]),
        dot4(x, [d, -a, -c, b]),
        dot4(x, [b, -d, c, -a]),
    ]
}

/// Round2 of every vector.
#[inline(always)]
fn round<const N: usize, const S: i32>(x: [V16; N]) -> [V16; N] {
    let r = V16::splat(1 << (S - 1));
    x.map(|v| v.adds(r).shr::<S>())
}

#[inline(always)]
fn load<const N: usize>(s: &[i16], stride: usize) -> [V16; N] {
    core::array::from_fn(|i| V16::load(&s[i * stride..]))
}

#[inline(always)]
fn store<const N: usize>(x: [V16; N], d: &mut [i16], stride: usize) {
    for (i, v) in x.into_iter().enumerate() {
        v.store(&mut d[i * stride..]);
    }
}

/// One size's two directions: `residual` and `coef` are N vectors of sixteen, row i at i x 16.
macro_rules! pair {
    ($fwd:ident, $inv:ident, $n:literal, $fd:ident, $fa:ident, $id:ident, $ia:ident, $transpose:ident,
     $before:literal, |$m:ident| $middle:expr, |$r:ident| $row:expr) => {
        /// Residual to coefficients: `columns` and `rows` are the kinds of the two passes.
        pub fn $fwd(residual: &[i16], coef: &mut [i16], columns: Kind, rows: Kind) {
            let x: [V16; $n] = load(residual, 16);
            let x = x.map(|v| v.shl::<$before>());
            let $m = if columns == Kind::Dct { $fd(x) } else { $fa(x) };
            let x = $transpose($middle);
            store(if rows == Kind::Dct { $fd(x) } else { $fa(x) }, coef, 16);
        }

        /// Coefficients to the residual the decoder adds.
        pub fn $inv(coef: &[i16], residual: &mut [i16], columns: Kind, rows: Kind) {
            let x: [V16; $n] = load(coef, 16);
            let $r = if rows == Kind::Dct { $id(x) } else { $ia(x) };
            let x = $transpose($row);
            let x = if columns == Kind::Dct { $id(x) } else { $ia(x) };
            store(round::<$n, 4>(x), residual, 16);
        }
    };
}

pair!(
    forward4x4,
    inverse4x4,
    4,
    fdct4,
    fadst4,
    idct4,
    iadst4,
    transpose4,
    2,
    |m| m,
    |r| r
);
pair!(
    forward8x8,
    inverse8x8,
    8,
    fdct8,
    fadst8,
    idct8,
    iadst8,
    transpose8,
    2,
    |m| round::<8, 1>(m),
    |r| round::<8, 1>(r)
);
pair!(
    forward16x16,
    inverse16x16,
    16,
    fdct16,
    fadst16,
    idct16,
    iadst16,
    transpose16,
    2,
    |m| round::<16, 2>(m),
    |r| round::<16, 2>(r)
);

/// Transposes 32x32, 32 values a row.
#[inline(always)]
fn transpose32(a: &[i16; 1024], d: &mut [i16; 1024]) {
    for (y, x) in [(0, 0), (0, 16), (16, 0), (16, 16)] {
        store(transpose16(load(&a[y * 32 + x..], 32)), &mut d[x * 32 + y..], 32);
    }
}

/// DCT only, as in the specification. Row i of `residual` at i x 32.
pub fn forward32x32(residual: &[i16; 1024], coef: &mut [i16; 1024]) {
    let (mut a, mut b) = ([0; 1024], [0; 1024]);
    for x in [0, 16] {
        let v: [V16; 32] = load(&residual[x..], 32);
        store(round::<32, 4>(fdct32(v.map(|v| v.shl::<2>()))), &mut a[x..], 32);
    }
    transpose32(&a, &mut b);
    for x in [0, 16] {
        store(fdct32(load(&b[x..], 32)), &mut coef[x..], 32);
    }
}

pub fn inverse32x32(coef: &[i16; 1024], residual: &mut [i16; 1024]) {
    let (mut a, mut b) = ([0; 1024], [0; 1024]);
    for x in [0, 16] {
        store(round::<32, 2>(idct32(load(&coef[x..], 32))), &mut a[x..], 32);
    }
    transpose32(&a, &mut b);
    for x in [0, 16] {
        store(round::<32, 4>(idct32(load(&b[x..], 32))), &mut residual[x..], 32);
    }
}
