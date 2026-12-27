//! Residual, forward 8x8 transform and quantiser (`crate::dct8::quant`) in AVX2.
//!
//! A residual is at most 255 and a row of `FORWARD` sums to at most 64 in magnitude,
//! so the first stage gives at most 16320 and the butterflies of the second at most 32640.
//! Both stages therefore take i16 inputs and give i32 outputs with `pmaddwd`. Two rows travel
//! in one register, one in each half.

use super::load::Block;
use crate::Quant8;
use core::arch::x86_64::*;

/// Rows 0 1, 2 3, 4 5 and 6 7 of an 8x8 block of i16.
type Pairs = [__m256i; 4];

/// The order of quarters that gathers halves split by an in-lane pack or unpack.
pub const EVEN_ODD: i32 = 0b11_01_10_00;
const SWAP: i32 = 0b01_00_11_10;

/// Two i16 factors for each pair of samples: `a` for the first, `b` for the second.
#[target_feature(enable = "avx2")]
#[inline]
fn factors(a: i16, b: i16) -> __m256i {
    _mm256_set1_epi32((i32::from(a) & 0xFFFF) | (i32::from(b) << 16))
}

#[target_feature(enable = "avx2")]
#[inline]
fn transpose16(v: Pairs) -> Pairs {
    let (r04, r15) = (
        _mm256_permute2x128_si256::<0x20>(v[0], v[2]),
        _mm256_permute2x128_si256::<0x31>(v[0], v[2]),
    );
    let (r26, r37) = (
        _mm256_permute2x128_si256::<0x20>(v[1], v[3]),
        _mm256_permute2x128_si256::<0x31>(v[1], v[3]),
    );
    let (a, b) = (_mm256_unpacklo_epi16(r04, r15), _mm256_unpackhi_epi16(r04, r15));
    let (c, d) = (_mm256_unpacklo_epi16(r26, r37), _mm256_unpackhi_epi16(r26, r37));
    [
        _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_unpacklo_epi32(a, c)),
        _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_unpackhi_epi32(a, c)),
        _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_unpacklo_epi32(b, d)),
        _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_unpackhi_epi32(b, d)),
    ]
}

/// The samples of a pair's two rows side by side, column by column.
#[target_feature(enable = "avx2")]
#[inline]
fn interleave(v: __m256i) -> __m256i {
    let q = _mm256_permute4x64_epi64::<EVEN_ODD>(v);
    let order = _mm_setr_epi8(0, 1, 8, 9, 2, 3, 10, 11, 4, 5, 12, 13, 6, 7, 14, 15);
    _mm256_shuffle_epi8(q, _mm256_broadcastsi128_si256(order))
}

/// `a.0 * p.0 + a.1 * p.1 + b.0 * q.0 + b.1 * q.1` in each column, of interleaved pairs.
#[target_feature(enable = "avx2")]
#[inline]
fn dot(a: __m256i, p: (i16, i16), b: __m256i, q: (i16, i16)) -> __m256i {
    _mm256_add_epi32(
        _mm256_madd_epi16(a, factors(p.0, p.1)),
        _mm256_madd_epi16(b, factors(q.0, q.1)),
    )
}

/// y = `FORWARD` x over the rows, column by column.
#[target_feature(enable = "avx2")]
#[inline]
fn forward_1d(x: Pairs) -> [__m256i; 8] {
    let (x76, x54) = (
        _mm256_permute4x64_epi64::<SWAP>(x[3]),
        _mm256_permute4x64_epi64::<SWAP>(x[2]),
    );
    // Sums 0 1 and 2 3, then differences 0 1 and 2 3.
    let (s, t) = (
        interleave(_mm256_add_epi16(x[0], x76)),
        interleave(_mm256_add_epi16(x[1], x54)),
    );
    let (d, e) = (
        interleave(_mm256_sub_epi16(x[0], x76)),
        interleave(_mm256_sub_epi16(x[1], x54)),
    );
    [
        dot(s, (8, 8), t, (8, 8)),
        dot(d, (12, 10), e, (6, 3)),
        dot(s, (8, 4), t, (-4, -8)),
        dot(d, (10, -3), e, (-12, -6)),
        dot(s, (8, -8), t, (-8, 8)),
        dot(d, (6, -12), e, (3, 10)),
        dot(s, (4, -8), t, (8, -4)),
        dot(d, (3, -6), e, (10, -12)),
    ]
}

#[target_feature(enable = "avx2")]
#[inline]
pub fn pack(a: __m256i, b: __m256i) -> __m256i {
    _mm256_permute4x64_epi64::<EVEN_ODD>(_mm256_packs_epi32(a, b))
}

/// Rows `2 i` and `2 i + 1` of a block of samples, as i16.
#[target_feature(enable = "avx2")]
#[inline]
pub fn samples(p: &Block, i: usize) -> __m256i {
    _mm256_cvtepu8_epi16(p.x16(i))
}

#[target_feature(enable = "avx2")]
fn quant_body(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
    // |W| < 2^20, so that a level before the cap fits 32 bits.
    assert!((20..64).contains(&q.qbits), "an 8x8 quantiser's shift of {}", q.qbits);
    let (s, p) = (Block::new(src, 16, 16, 4), Block::new(pred, 16, 16, 4));
    let x = [
        _mm256_sub_epi16(samples(&s, 0), samples(&p, 0)),
        _mm256_sub_epi16(samples(&s, 1), samples(&p, 1)),
        _mm256_sub_epi16(samples(&s, 2), samples(&p, 2)),
        _mm256_sub_epi16(samples(&s, 3), samples(&p, 3)),
    ];
    let t = forward_1d(transpose16(x));
    let w = forward_1d(transpose16([
        pack(t[0], t[1]),
        pack(t[2], t[3]),
        pack(t[4], t[5]),
        pack(t[6], t[7]),
    ]));
    let (f, cap) = (_mm256_set1_epi64x(q.f as i64), _mm256_set1_epi32(q.cap));
    let shift = _mm_cvtsi32_si128(q.qbits as i32);
    let mut out = [0; 64];
    let rows = out.as_chunks_mut::<8>().0.iter_mut().zip(q.mf.as_chunks::<8>().0);
    for (w, (out, mf)) in w.into_iter().zip(rows) {
        let a = _mm256_abs_epi32(w);
        // SAFETY: `mf` is 32 readable bytes; loadu needs no alignment.
        let mf = unsafe { _mm256_loadu_si256(mf.as_ptr().cast()) };
        let even = _mm256_add_epi64(_mm256_mul_epu32(a, mf), f);
        let odd = _mm256_mul_epu32(_mm256_srli_epi64::<32>(a), _mm256_srli_epi64::<32>(mf));
        let odd = _mm256_srl_epi64(_mm256_add_epi64(odd, f), shift);
        let even = _mm256_srl_epi64(even, shift);
        let mag = _mm256_blend_epi32::<0b1010_1010>(even, _mm256_slli_epi64::<32>(odd));
        let level = _mm256_sign_epi32(_mm256_min_epu32(mag, cap), w);
        // SAFETY: `out` holds the 32 bytes storeu writes; no alignment is needed.
        unsafe { _mm256_storeu_si256(out.as_mut_ptr().cast(), level) };
    }
    out
}

pub fn quant(src: &[u8; 64], pred: &[u8; 64], q: &Quant8) -> [i32; 64] {
    // SAFETY: reachable only through the table of an ISA with AVX2, built for a CPU that has
    // it (`Isa::available`).
    unsafe { quant_body(src, pred, q) }
}
