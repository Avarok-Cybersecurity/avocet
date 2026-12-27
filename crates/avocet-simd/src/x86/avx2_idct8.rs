//! Scaling, inverse 8x8 transform and construction (`crate::dct8::recon`) in AVX2: i32 lanes up
//! to the residual, as the scaled levels need them, and saturating i16 from there.

use super::avx2_dct8::{EVEN_ODD, pack, samples};
use super::load::Block;
use crate::Scale8;
use core::arch::x86_64::*;

#[target_feature(enable = "avx2")]
#[inline]
fn row(p: &[i32; 64], i: usize) -> __m256i {
    let r: &[i32] = &p[8 * i..8 * i + 8];
    // SAFETY: `r` is 32 readable bytes; loadu needs no alignment.
    unsafe { _mm256_loadu_si256(r.as_ptr().cast()) }
}

#[target_feature(enable = "avx2")]
#[inline]
fn transpose32(v: [__m256i; 8]) -> [__m256i; 8] {
    let (a0, a1) = (_mm256_unpacklo_epi32(v[0], v[1]), _mm256_unpackhi_epi32(v[0], v[1]));
    let (a2, a3) = (_mm256_unpacklo_epi32(v[2], v[3]), _mm256_unpackhi_epi32(v[2], v[3]));
    let (a4, a5) = (_mm256_unpacklo_epi32(v[4], v[5]), _mm256_unpackhi_epi32(v[4], v[5]));
    let (a6, a7) = (_mm256_unpacklo_epi32(v[6], v[7]), _mm256_unpackhi_epi32(v[6], v[7]));
    let (b0, b1) = (_mm256_unpacklo_epi64(a0, a2), _mm256_unpackhi_epi64(a0, a2));
    let (b2, b3) = (_mm256_unpacklo_epi64(a1, a3), _mm256_unpackhi_epi64(a1, a3));
    let (b4, b5) = (_mm256_unpacklo_epi64(a4, a6), _mm256_unpackhi_epi64(a4, a6));
    let (b6, b7) = (_mm256_unpacklo_epi64(a5, a7), _mm256_unpackhi_epi64(a5, a7));
    [
        _mm256_permute2x128_si256::<0x20>(b0, b4),
        _mm256_permute2x128_si256::<0x20>(b1, b5),
        _mm256_permute2x128_si256::<0x20>(b2, b6),
        _mm256_permute2x128_si256::<0x20>(b3, b7),
        _mm256_permute2x128_si256::<0x31>(b0, b4),
        _mm256_permute2x128_si256::<0x31>(b1, b5),
        _mm256_permute2x128_si256::<0x31>(b2, b6),
        _mm256_permute2x128_si256::<0x31>(b3, b7),
    ]
}

#[target_feature(enable = "avx2")]
#[inline]
fn add(a: __m256i, b: __m256i) -> __m256i {
    _mm256_add_epi32(a, b)
}

#[target_feature(enable = "avx2")]
#[inline]
fn sub(a: __m256i, b: __m256i) -> __m256i {
    _mm256_sub_epi32(a, b)
}

#[target_feature(enable = "avx2")]
#[inline]
fn half(a: __m256i) -> __m256i {
    _mm256_srai_epi32::<1>(a)
}

#[target_feature(enable = "avx2")]
#[inline]
fn quarter(a: __m256i) -> __m256i {
    _mm256_srai_epi32::<2>(a)
}

/// One-dimensional inverse of 8-358..8-381, lane by lane, the names as in `crate::dct8`.
#[target_feature(enable = "avx2")]
#[inline]
fn inverse_1d(d: [__m256i; 8]) -> [__m256i; 8] {
    let (e0, e2) = (add(d[0], d[4]), sub(d[0], d[4]));
    let e4 = sub(half(d[2]), d[6]);
    let e6 = add(d[2], half(d[6]));
    let e1 = sub(sub(d[5], d[3]), add(d[7], half(d[7])));
    let e3 = sub(add(d[1], d[7]), add(d[3], half(d[3])));
    let e5 = add(sub(d[7], d[1]), add(d[5], half(d[5])));
    let e7 = add(add(d[3], d[5]), add(d[1], half(d[1])));
    let (f0, f6) = (add(e0, e6), sub(e0, e6));
    let (f2, f4) = (add(e2, e4), sub(e2, e4));
    let f1 = add(e1, quarter(e7));
    let f3 = add(e3, quarter(e5));
    let f5 = sub(quarter(e3), e5);
    let f7 = sub(e7, quarter(e1));
    [
        add(f0, f7),
        add(f2, f5),
        add(f4, f3),
        add(f6, f1),
        sub(f6, f1),
        sub(f4, f3),
        sub(f2, f5),
        sub(f0, f7),
    ]
}

#[target_feature(enable = "avx2")]
fn recon_body(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
    let (round, right, left) = if s.e >= 6 {
        (0, 0, s.e - 6)
    } else {
        (1 << (5 - s.e), 6 - s.e, 0)
    };
    let (round, right, left) = (
        _mm256_set1_epi32(round),
        _mm_cvtsi32_si128(right),
        _mm_cvtsi32_si128(left),
    );
    let mut d = [_mm256_setzero_si256(); 8];
    for (i, d) in d.iter_mut().enumerate() {
        let v = _mm256_add_epi32(_mm256_mullo_epi32(row(c, i), row(s.ls, i)), round);
        *d = _mm256_sll_epi32(_mm256_sra_epi32(v, right), left);
    }
    let mut g = transpose32(inverse_1d(transpose32(d)));
    // Row 0 reaches every output of the column stage once and unshifted: the rounding of 8-406.
    g[0] = add(g[0], _mm256_set1_epi32(32));
    let m = inverse_1d(g);
    let p = Block::new(pred, 16, 16, 4);
    let mut pair = [_mm256_setzero_si256(); 4];
    for (i, v) in pair.iter_mut().enumerate() {
        let r = pack(_mm256_srai_epi32::<6>(m[2 * i]), _mm256_srai_epi32::<6>(m[2 * i + 1]));
        *v = _mm256_adds_epi16(r, samples(&p, i));
    }
    let mut out = [0; 64];
    for (k, side) in out.as_chunks_mut::<32>().0.iter_mut().enumerate() {
        let u = _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_packus_epi16(pair[2 * k], pair[2 * k + 1]));
        // SAFETY: `side` holds the 32 bytes storeu writes; no alignment is needed.
        unsafe { _mm256_storeu_si256(side.as_mut_ptr().cast(), u) };
    }
    out
}

pub fn recon(pred: &[u8; 64], c: &[i32; 64], s: &Scale8) -> [u8; 64] {
    // SAFETY: reachable only through the table of an ISA with AVX2, built for a CPU that has
    // it (`Isa::available`).
    unsafe { recon_body(pred, c, s) }
}
