//! SSE4.1 pixel kernels: residual-transform-quantise of an 8x8 region (two 4x4 blocks per
//! 8-lane i16 vector, as the NEON form), the rounded average (`pavgb`, exactly
//! (a + b + 1) >> 1), chroma interpolation (`pmaddubsw` on interleaved neighbours, then
//! (v + 32) >> 6) and the 4x4 reconstruction in i32 lanes.

use super::load::{Block, BlockMut};
use super::sse41::transpose;
use crate::{Quant4, Quant8x8Out};
use core::arch::x86_64::*;

#[target_feature(enable = "sse4.1")]
#[inline]
pub fn forward(x: [__m128i; 4]) -> [__m128i; 4] {
    let (s03, d03) = (_mm_add_epi16(x[0], x[3]), _mm_sub_epi16(x[0], x[3]));
    let (s12, d12) = (_mm_add_epi16(x[1], x[2]), _mm_sub_epi16(x[1], x[2]));
    [
        _mm_add_epi16(s03, s12),
        _mm_add_epi16(_mm_slli_epi16::<1>(d03), d12),
        _mm_sub_epi16(s03, s12),
        _mm_sub_epi16(d03, _mm_slli_epi16::<1>(d12)),
    ]
}

/// min((|w| x mf + f) >> qbits, cap) with w's sign, for 8 lanes (two blocks' rows).
#[target_feature(enable = "sse4.1")]
#[inline]
fn quant8(w: __m128i, mf: __m128i, f: __m128i, shift: __m128i, cap: __m128i) -> [[i32; 4]; 2] {
    let mag = _mm_abs_epi16(w);
    let (lo, hi) = (_mm_mullo_epi16(mag, mf), _mm_mulhi_epu16(mag, mf));
    let half = |p: __m128i, w32: __m128i| {
        let q = _mm_min_epu32(_mm_srl_epi32(_mm_add_epi32(p, f), shift), cap);
        let sign = _mm_srai_epi32::<31>(w32);
        let v = _mm_sub_epi32(_mm_xor_si128(q, sign), sign);
        let mut out = [0i32; 4];
        // SAFETY: `out` holds the 16 bytes storeu writes; no alignment is needed.
        unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), v) };
        out
    };
    let w_hi = _mm_cvtepi16_epi32(_mm_srli_si128::<8>(w));
    [
        half(_mm_unpacklo_epi16(lo, hi), _mm_cvtepi16_epi32(w)),
        half(_mm_unpackhi_epi16(lo, hi), w_hi),
    ]
}

#[target_feature(enable = "sse4.1")]
fn sub_quant_body(src: &[u8], ss: usize, pred: &[u8], ps: usize, q: &Quant4) -> Quant8x8Out {
    let (s, p) = (Block::new(src, ss, 8, 8), Block::new(pred, ps, 8, 8));
    let (f, cap) = (_mm_set1_epi32(q.f as i32), _mm_set1_epi32(q.cap as i32));
    let shift = _mm_cvtsi32_si128(q.qbits as i32);
    let mf: [__m128i; 4] = core::array::from_fn(|m| {
        let r: [i16; 4] = core::array::from_fn(|i| q.mf[4 * m + i] as i16);
        _mm_set_epi16(r[3], r[2], r[1], r[0], r[3], r[2], r[1], r[0])
    });
    let mut out = ([[0i32; 16]; 4], [0i32; 4]);
    for half in 0..2 {
        let rows: [__m128i; 4] = core::array::from_fn(|r| {
            let y = 4 * half + r;
            _mm_sub_epi16(_mm_cvtepu8_epi16(s.x8(y)), _mm_cvtepu8_epi16(p.x8(y)))
        });
        let w = forward(transpose(forward(transpose(rows))));
        for (m, row) in w.iter().enumerate() {
            let [a, b] = quant8(*row, mf[m], f, shift, cap);
            out.0[2 * half][4 * m..4 * m + 4].copy_from_slice(&a);
            out.0[2 * half + 1][4 * m..4 * m + 4].copy_from_slice(&b);
        }
        out.1[2 * half] = i32::from(_mm_extract_epi16::<0>(w[0]) as i16);
        out.1[2 * half + 1] = i32::from(_mm_extract_epi16::<4>(w[0]) as i16);
    }
    out
}

pub fn sub_quant8x8(src: &[u8], ss: usize, pred: &[u8], ps: usize, q: &Quant4) -> Quant8x8Out {
    assert!(
        q.mf.iter().all(|&m| m <= 0xFFFF) && q.f < 1 << 31 && q.qbits < 32,
        "quantiser out of range"
    );
    // SAFETY: reachable only through the SSE4.1 (or AVX2) table, built for a CPU that has
    // SSE4.1 (`Isa::available`).
    unsafe { sub_quant_body(src, ss, pred, ps, q) }
}

#[target_feature(enable = "sse4.1")]
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
fn avg2_body(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) {
    assert!(matches!(w, 16 | 8 | 4), "average block width {w}");
    let (a, b) = (Block::new(a, sa, w, h), Block::new(b, sb, w, h));
    let mut d = BlockMut::new(dst, ds, w, h);
    for r in 0..h {
        let (va, vb) = match w {
            16 => (a.x16(r), b.x16(r)),
            8 => (a.x8(r), b.x8(r)),
            _ => (a.x4(r), b.x4(r)),
        };
        d.put(r, w, _mm_avg_epu8(va, vb));
    }
}

#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn avg2(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) {
    // SAFETY: as `sub_quant8x8`.
    unsafe { avg2_body(dst, ds, a, sa, b, sb, w, h) }
}

#[target_feature(enable = "sse4.1")]
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
fn chroma_body(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8) {
    assert!(xf < 8 && yf < 8, "chroma fractions {xf} {yf}");
    assert!(matches!(w, 8 | 4), "chroma block width {w}");
    let s = Block::new(src, ss, w + 1, h + 1);
    let s1 = Block::new(&src[1..], ss, w, h + 1);
    let d = BlockMut::new(dst, ds, w, h);
    let pair = |l: u8, r: u8| i16::from_le_bytes([l, r]);
    let weights = (pair((8 - xf) * (8 - yf), xf * (8 - yf)), pair((8 - xf) * yf, xf * yf));
    match w {
        8 => chroma_rows::<8>(s, s1, d, h, weights),
        _ => chroma_rows::<4>(s, s1, d, h, weights),
    }
}

/// The rows of `chroma_body`, `W` wide, whose loads and stores take no branch: each output
/// row from rows r and r + 1 of `s` (and of `s1`, one sample in), interleaved so that one
/// `pmaddubsw` weighs a sample and its right neighbour. Weights <= 64 and samples <= 255:
/// each pair's sum <= 64 x 255 fits i16.
#[target_feature(enable = "sse4.1")]
#[inline]
fn chroma_rows<const W: usize>(s: Block, s1: Block, mut d: BlockMut, h: usize, (top, bot): (i16, i16)) {
    let row = |r: usize| match W {
        8 => _mm_unpacklo_epi8(s.x8(r), s1.x8(r)),
        _ => _mm_unpacklo_epi8(s.x4(r), s1.x4(r)),
    };
    let (top, bot, half) = (_mm_set1_epi16(top), _mm_set1_epi16(bot), _mm_set1_epi16(32));
    let mut cur = row(0);
    for r in 0..h {
        let next = row(r + 1);
        let v = _mm_add_epi16(_mm_maddubs_epi16(cur, top), _mm_maddubs_epi16(next, bot));
        let v = _mm_srli_epi16::<6>(_mm_add_epi16(v, half));
        d.put(r, W, _mm_packus_epi16(v, v));
        cur = next;
    }
}

#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn chroma_mc(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8) {
    // SAFETY: as `sub_quant8x8`.
    unsafe { chroma_body(dst, ds, src, ss, w, h, xf, yf) }
}

#[target_feature(enable = "sse4.1")]
#[inline]
fn transpose32(v: [__m128i; 4]) -> [__m128i; 4] {
    let (t0, t1) = (_mm_unpacklo_epi32(v[0], v[1]), _mm_unpacklo_epi32(v[2], v[3]));
    let (t2, t3) = (_mm_unpackhi_epi32(v[0], v[1]), _mm_unpackhi_epi32(v[2], v[3]));
    [
        _mm_unpacklo_epi64(t0, t1),
        _mm_unpackhi_epi64(t0, t1),
        _mm_unpacklo_epi64(t2, t3),
        _mm_unpackhi_epi64(t2, t3),
    ]
}

#[target_feature(enable = "sse4.1")]
#[inline]
fn inverse(d: [__m128i; 4]) -> [__m128i; 4] {
    let (e0, e1) = (_mm_add_epi32(d[0], d[2]), _mm_sub_epi32(d[0], d[2]));
    let e2 = _mm_sub_epi32(_mm_srai_epi32::<1>(d[1]), d[3]);
    let e3 = _mm_add_epi32(d[1], _mm_srai_epi32::<1>(d[3]));
    [
        _mm_add_epi32(e0, e3),
        _mm_add_epi32(e1, e2),
        _mm_sub_epi32(e1, e2),
        _mm_sub_epi32(e0, e3),
    ]
}

#[target_feature(enable = "sse4.1")]
fn idct_body(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]) {
    let p = Block::new(pred, ps, 4, 4);
    let mut out = BlockMut::new(dst, ds, 4, 4);
    let rows: [__m128i; 4] = core::array::from_fn(|i| {
        let r: &[i32; 4] = d[4 * i..4 * i + 4].try_into().expect("4 coefficients");
        // SAFETY: `r` is 16 readable bytes; loadu needs no alignment.
        unsafe { _mm_loadu_si128(r.as_ptr().cast()) }
    });
    let h = inverse(transpose32(inverse(transpose32(rows))));
    for (y, row) in h.iter().enumerate() {
        let r = _mm_srai_epi32::<6>(_mm_add_epi32(*row, _mm_set1_epi32(32)));
        let v = _mm_add_epi32(r, _mm_cvtepu8_epi32(p.x4(y)));
        let v = _mm_packs_epi32(v, v);
        out.put(y, 4, _mm_packus_epi16(v, v));
    }
}

pub fn idct4x4_add(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]) {
    // SAFETY: as `sub_quant8x8`.
    unsafe { idct_body(dst, ds, pred, ps, d) }
}
