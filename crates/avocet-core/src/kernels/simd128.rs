//! Hand-written WebAssembly simd128 versions of the hottest kernels (WP9 round 3): SAD and
//! SATD, and the lookahead's 2x2 box average. Each returns exactly what its portable
//! counterpart returns (`tests/simd128.rs`); only the wasm32 build with simd128 compiles them.
//!
//! Everything is safe Rust: vectors are built from fixed-size arrays (`u8x16(..)`, which LLVM
//! folds into one `v128.load`) and every operation is a safe `core::arch::wasm32` function.

use crate::transform::quant::{DeadZone, quant4x4_params};
use core::arch::wasm32::*;

/// The 16 samples at `p[at..at + 16]` as one vector.
#[inline(always)]
fn load16(p: &[u8], at: usize) -> v128 {
    let r: &[u8; 16] = p[at..at + 16].try_into().expect("16 samples");
    u8x16(
        r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], r[9], r[10], r[11], r[12], r[13], r[14], r[15],
    )
}

/// The 8 samples at `p[at..at + 8]`, widened to u16 lanes.
#[inline(always)]
fn load8_wide(p: &[u8], at: usize) -> v128 {
    let r: &[u8; 8] = p[at..at + 8].try_into().expect("8 samples");
    u16x8_extend_low_u8x16(u8x16(
        r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], 0, 0, 0, 0, 0, 0, 0, 0,
    ))
}

#[inline(always)]
fn absdiff(a: v128, b: v128) -> v128 {
    v128_or(u8x16_sub_sat(a, b), u8x16_sub_sat(b, a))
}

#[inline(always)]
fn sum_u16(v: v128) -> u32 {
    let w = u32x4_extadd_pairwise_u16x8(v);
    u32x4_extract_lane::<0>(w) + u32x4_extract_lane::<1>(w) + u32x4_extract_lane::<2>(w) + u32x4_extract_lane::<3>(w)
}

#[inline(always)]
fn sum_i32(v: v128) -> u32 {
    (i32x4_extract_lane::<0>(v) + i32x4_extract_lane::<1>(v) + i32x4_extract_lane::<2>(v) + i32x4_extract_lane::<3>(v))
        as u32
}

/// SAD of a 16-wide block of `h` rows (h <= 16: each u16 lane gathers at most 2 x 16 x 255).
pub fn sad16(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    assert!(h <= 16, "sad16 takes at most 16 rows");
    let mut acc = u16x8_splat(0);
    for r in 0..h {
        let d = absdiff(load16(a, r * sa), load16(b, r * sb));
        acc = i16x8_add(acc, u16x8_extadd_pairwise_u8x16(d));
    }
    sum_u16(acc)
}

/// The 4-point vertical Hadamard of four rows of differences, lane by lane.
#[inline(always)]
fn vertical(d: [v128; 4]) -> [v128; 4] {
    let (s01, t01) = (i16x8_add(d[0], d[1]), i16x8_sub(d[0], d[1]));
    let (s23, t23) = (i16x8_add(d[2], d[3]), i16x8_sub(d[2], d[3]));
    [
        i16x8_add(s01, s23),
        i16x8_sub(s01, s23),
        i16x8_add(t01, t23),
        i16x8_sub(t01, t23),
    ]
}

const ONES: v128 = i16x8(1, 1, 1, 1, 1, 1, 1, 1);
const ALT: v128 = i16x8(1, -1, 1, -1, 1, -1, 1, -1);

/// The horizontal stage of two 4x4 blocks' row (lanes 0-3 and 4-7 of `v`, already
/// transformed vertically): the first butterfly as two pairwise dot products, the last as
/// max(|a|, |c|) (|a + c| + |a - c| = 2 max(|a|, |c|)). Every pair's max lands in both of its
/// lanes, so the lanes sum to twice this row's share of the SATD.
#[inline(always)]
fn horizontal(v: v128) -> v128 {
    let e = i16x8_narrow_i32x4(i32x4_dot_i16x8(v, ONES), i32x4_dot_i16x8(v, ALT));
    let a = i16x8_abs(e);
    i16x8_max(a, i16x8_shuffle::<1, 0, 3, 2, 5, 4, 7, 6>(a, a))
}

/// SATD of a `w`-wide block (16 or 8) of `h` rows (a multiple of 4, at most 16).
pub fn satd(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    assert!(h.is_multiple_of(4) && h <= 16, "SATD block height {h}");
    let mut total = i32x4_splat(0);
    for y in (0..h).step_by(4) {
        let mut acc = i16x8_splat(0);
        match w {
            16 => {
                let rows: [(v128, v128); 4] = core::array::from_fn(|r| {
                    let (va, vb) = (load16(a, (y + r) * sa), load16(b, (y + r) * sb));
                    (
                        i16x8_sub(u16x8_extend_low_u8x16(va), u16x8_extend_low_u8x16(vb)),
                        i16x8_sub(u16x8_extend_high_u8x16(va), u16x8_extend_high_u8x16(vb)),
                    )
                });
                for v in vertical(rows.map(|r| r.0))
                    .into_iter()
                    .chain(vertical(rows.map(|r| r.1)))
                {
                    acc = i16x8_add(acc, horizontal(v));
                }
            }
            8 => {
                let rows =
                    core::array::from_fn(|r| i16x8_sub(load8_wide(a, (y + r) * sa), load8_wide(b, (y + r) * sb)));
                for v in vertical(rows) {
                    acc = i16x8_add(acc, horizontal(v));
                }
            }
            _ => panic!("simd128 SATD block width {w}"),
        }
        total = i32x4_add(total, i32x4_extadd_pairwise_i16x8(acc));
    }
    sum_i32(total) / 2
}

/// SATD of one 4x4 block given its source and prediction samples in raster order.
pub fn satd4x4(s: &[u8; 16], p: &[u8; 16]) -> u32 {
    let (vs, vp) = (load16(s, 0), load16(p, 0));
    // Rows 0 | 1 and 2 | 3.
    let lo = i16x8_sub(u16x8_extend_low_u8x16(vs), u16x8_extend_low_u8x16(vp));
    let hi = i16x8_sub(u16x8_extend_high_u8x16(vs), u16x8_extend_high_u8x16(vp));
    // Vertical: (r0 + r2 | r1 + r3) and (r0 - r2 | r1 - r3), then each against its other half.
    let (s02, d02) = (i16x8_add(lo, hi), i16x8_sub(lo, hi));
    let (s_sw, d_sw) = (i64x2_shuffle::<1, 0>(s02, s02), i64x2_shuffle::<1, 0>(d02, d02));
    let x = i64x2_shuffle::<0, 2>(i16x8_add(s02, s_sw), i16x8_sub(s02, s_sw));
    let y = i64x2_shuffle::<0, 2>(i16x8_add(d02, d_sw), i16x8_sub(d02, d_sw));
    let acc = i16x8_add(horizontal(x), horizontal(y));
    sum_i32(i32x4_extadd_pairwise_i16x8(acc)) / 2
}

/// The largest |W| `quant4x4` takes: |W| x MF (MF <= 13107) plus f (< 2^22) stays below 2^32,
/// so the u32 lanes hold the exact u64 result. A 4x4 transform of 8-bit residuals gives at
/// most 36 x 255 = 9180.
pub const QUANT_U32_LIMIT: u32 = 327_000;

/// `quant4x4_dz` in u32 lanes (WP9 round 4): `None` when a coefficient exceeds
/// `QUANT_U32_LIMIT`, and the caller then takes the u64 path.
#[inline]
pub fn quant4x4(w: &[i32; 16], qp: u8, max_level: i32, dz: DeadZone) -> Option<[i32; 16]> {
    let (mf, f, qbits) = quant4x4_params(qp, dz);
    quant4x4_with(w, mf, f as u32, qbits, max_level as u32)
}

/// `quant4x4` with the quantiser given as its step, offset, shift and cap (`Quant4`'s fields).
pub fn quant4x4_with(w: &[i32; 16], mf: &[u32; 16], f: u32, qbits: u32, cap: u32) -> Option<[i32; 16]> {
    let (f, cap, limit) = (u32x4_splat(f), u32x4_splat(cap), u32x4_splat(QUANT_U32_LIMIT));
    let mut out = [0i32; 16];
    let mut over = u32x4_splat(0);
    for r in 0..4 {
        let v = i32x4(w[4 * r], w[4 * r + 1], w[4 * r + 2], w[4 * r + 3]);
        let m = u32x4(mf[4 * r], mf[4 * r + 1], mf[4 * r + 2], mf[4 * r + 3]);
        let a = i32x4_abs(v);
        over = v128_or(over, u32x4_gt(a, limit));
        let mag = u32x4_min(u32x4_shr(i32x4_add(i32x4_mul(a, m), f), qbits), cap);
        let sign = i32x4_shr(v, 31);
        let q = i32x4_sub(v128_xor(mag, sign), sign);
        out[4 * r..4 * r + 4].copy_from_slice(&[
            i32x4_extract_lane::<0>(q),
            i32x4_extract_lane::<1>(q),
            i32x4_extract_lane::<2>(q),
            i32x4_extract_lane::<3>(q),
        ]);
    }
    (!v128_any_true(over)).then_some(out)
}

/// `halve`: per step, 16 outputs from each row's pair sums (`extadd_pairwise`), the two rows
/// added, `(s + 2) >> 2`, narrowed (s is at most 1020); the rest of a row by the portable
/// loop. Called once per picture, and kept out of line (its loop written here, not in a
/// closure) so that the kernels-are-vector gate finds the arithmetic under this name.
#[inline(never)]
pub fn halve(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    for y in 0..h {
        let out = &mut dst[y * ds..][..w];
        let (r0, r1) = (&src[2 * y * ss..][..2 * w], &src[(2 * y + 1) * ss..][..2 * w]);
        let quarter = |at: usize| {
            let s = i16x8_add(
                u16x8_extadd_pairwise_u8x16(load16(r0, at)),
                u16x8_extadd_pairwise_u8x16(load16(r1, at)),
            );
            u16x8_shr(i16x8_add(s, u16x8_splat(2)), 2)
        };
        let mut x = 0;
        while x + 16 <= w {
            let v = u8x16_narrow_i16x8(quarter(2 * x), quarter(2 * x + 16));
            out[x..x + 8].copy_from_slice(&i64x2_extract_lane::<0>(v).to_le_bytes());
            out[x + 8..x + 16].copy_from_slice(&i64x2_extract_lane::<1>(v).to_le_bytes());
            x += 16;
        }
        super::halve::row_from(out, r0, r1, x);
    }
}
