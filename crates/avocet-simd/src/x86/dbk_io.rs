//! The deblocking kernels' memory side: each edge's window checked once (`BlockMut`), its
//! sample sets loaded into lanes (vertical edges through unpack transposes), filtered by
//! `dbk` and stored back. SSE4.1 only: an edge is 16 sample sets, one 128-bit register, so
//! the AVX2 table uses these too.

use super::dbk::{array16, chroma, lanes, luma};
use super::load::BlockMut;
use crate::EdgeFilter;
use core::arch::x86_64::*;

/// 16 rows of 8 bytes (each in a low half) to 8 vectors: vector j holds byte j of rows 0-15.
#[target_feature(enable = "sse4.1")]
#[inline]
fn rows_to_columns(r: [__m128i; 16]) -> [__m128i; 8] {
    let a: [__m128i; 8] = core::array::from_fn(|i| _mm_unpacklo_epi8(r[2 * i], r[2 * i + 1]));
    // b[i]: columns 0-3 (lo) or 4-7 (hi) of rows 4i..4i + 4, four bytes per column.
    let lo: [__m128i; 4] = core::array::from_fn(|i| _mm_unpacklo_epi16(a[2 * i], a[2 * i + 1]));
    let hi: [__m128i; 4] = core::array::from_fn(|i| _mm_unpackhi_epi16(a[2 * i], a[2 * i + 1]));
    let mut out = [_mm_setzero_si128(); 8];
    for (g, b) in [lo, hi].into_iter().enumerate() {
        let (c0, c1) = (_mm_unpacklo_epi32(b[0], b[1]), _mm_unpackhi_epi32(b[0], b[1]));
        let (d0, d1) = (_mm_unpacklo_epi32(b[2], b[3]), _mm_unpackhi_epi32(b[2], b[3]));
        out[4 * g] = _mm_unpacklo_epi64(c0, d0);
        out[4 * g + 1] = _mm_unpackhi_epi64(c0, d0);
        out[4 * g + 2] = _mm_unpacklo_epi64(c1, d1);
        out[4 * g + 3] = _mm_unpackhi_epi64(c1, d1);
    }
    out
}

/// The inverse of `rows_to_columns`: row k (k < 16) in the low half of element k.
#[target_feature(enable = "sse4.1")]
#[inline]
fn columns_to_rows(c: [__m128i; 8]) -> [__m128i; 16] {
    let mut out = [_mm_setzero_si128(); 16];
    for half in 0..2 {
        // a[i]: rows 8 * half.. of columns 2i, 2i + 1, two bytes per row.
        let a: [__m128i; 4] = core::array::from_fn(|i| {
            if half == 0 {
                _mm_unpacklo_epi8(c[2 * i], c[2 * i + 1])
            } else {
                _mm_unpackhi_epi8(c[2 * i], c[2 * i + 1])
            }
        });
        let (b0, b1) = (_mm_unpacklo_epi16(a[0], a[1]), _mm_unpackhi_epi16(a[0], a[1]));
        let (b2, b3) = (_mm_unpacklo_epi16(a[2], a[3]), _mm_unpackhi_epi16(a[2], a[3]));
        let pairs = [
            _mm_unpacklo_epi32(b0, b2),
            _mm_unpackhi_epi32(b0, b2),
            _mm_unpacklo_epi32(b1, b3),
            _mm_unpackhi_epi32(b1, b3),
        ];
        for (p, v) in pairs.into_iter().enumerate() {
            out[8 * half + 2 * p] = v;
            out[8 * half + 2 * p + 1] = _mm_srli_si128::<8>(v);
        }
    }
    out
}

/// The bytes of each 4-byte group of `x` transposed (a 4x4 byte transpose; its own inverse).
#[target_feature(enable = "sse4.1")]
#[inline]
fn bytes4(x: [__m128i; 4]) -> [__m128i; 4] {
    let m = array16(&[0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15]);
    core::array::from_fn(|i| _mm_shuffle_epi8(x[i], m))
}

/// A 4x4 transpose of the 4-byte groups of four vectors (its own inverse).
#[target_feature(enable = "sse4.1")]
#[inline]
fn groups4(x: [__m128i; 4]) -> [__m128i; 4] {
    let (t0, t1) = (_mm_unpacklo_epi32(x[0], x[1]), _mm_unpackhi_epi32(x[0], x[1]));
    let (t2, t3) = (_mm_unpacklo_epi32(x[2], x[3]), _mm_unpackhi_epi32(x[2], x[3]));
    [
        _mm_unpacklo_epi64(t0, t2),
        _mm_unpackhi_epi64(t0, t2),
        _mm_unpacklo_epi64(t1, t3),
        _mm_unpackhi_epi64(t1, t3),
    ]
}

#[target_feature(enable = "sse4.1")]
fn luma_h_body(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    let mut b = BlockMut::new(pix, stride, 16, 8);
    let mut v: [__m128i; 8] = core::array::from_fn(|r| b.get16(r));
    luma(&mut v, &lanes(f, false));
    for (r, row) in v.iter().enumerate().take(7).skip(1) {
        b.put(r, 16, *row);
    }
}

#[target_feature(enable = "sse4.1")]
fn luma_v_body(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    let mut b = BlockMut::new(pix, stride, 8, 16);
    let mut v = rows_to_columns(core::array::from_fn(|k| b.get8(k)));
    luma(&mut v, &lanes(f, false));
    for (k, row) in columns_to_rows(v).iter().enumerate() {
        b.put(k, 8, *row);
    }
}

#[target_feature(enable = "sse4.1")]
fn chroma_h_body(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    let (mut b, mut r) = (BlockMut::new(cb, stride, 8, 4), BlockMut::new(cr, stride, 8, 4));
    let mut v: [__m128i; 4] = core::array::from_fn(|k| _mm_unpacklo_epi64(b.get8(k), r.get8(k)));
    chroma(&mut v, &lanes(f, true));
    for (k, row) in v.iter().enumerate().take(3).skip(1) {
        b.put(k, 8, *row);
        r.put(k, 8, _mm_srli_si128::<8>(*row));
    }
}

#[target_feature(enable = "sse4.1")]
fn chroma_v_body(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    let (mut b, mut r) = (BlockMut::new(cb, stride, 4, 8), BlockMut::new(cr, stride, 4, 8));
    // Rows 0-7 of Cb then of Cr, 4 samples each, four rows per vector.
    let mut buf = [0u8; 64];
    for k in 0..8 {
        buf[4 * k..4 * k + 4].copy_from_slice(&b.get4(k));
        buf[32 + 4 * k..32 + 4 * k + 4].copy_from_slice(&r.get4(k));
    }
    let quarter = |i: usize| -> &[u8; 16] { buf[16 * i..16 * i + 16].try_into().expect("16 bytes") };
    // 16 rows of 4 bytes to 4 vectors of one byte position each, and back.
    let mut v = groups4(bytes4(core::array::from_fn(|i| array16(quarter(i)))));
    chroma(&mut v, &lanes(f, true));
    let out = bytes4(groups4(v));
    for (i, q) in out.iter().enumerate() {
        let mut w = [0u8; 16];
        // SAFETY: `w` holds the 16 bytes storeu writes; no alignment is needed.
        unsafe { _mm_storeu_si128(w.as_mut_ptr().cast(), *q) };
        buf[16 * i..16 * i + 16].copy_from_slice(&w);
    }
    for k in 0..8 {
        let row = |o: usize| _mm_cvtsi32_si128(i32::from_le_bytes(buf[o..o + 4].try_into().expect("4 samples")));
        b.put(k, 4, row(4 * k));
        r.put(k, 4, row(32 + 4 * k));
    }
}

pub fn luma_h(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: reachable only through the SSE4.1 (or AVX2) table, built for a CPU that has
    // SSE4.1 (`Isa::available`).
    unsafe { luma_h_body(pix, stride, f) }
}

pub fn luma_v(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: as `luma_h`.
    unsafe { luma_v_body(pix, stride, f) }
}

pub fn chroma_h(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: as `luma_h`.
    unsafe { chroma_h_body(cb, cr, stride, f) }
}

pub fn chroma_v(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: as `luma_h`.
    unsafe { chroma_v_body(cb, cr, stride, f) }
}
