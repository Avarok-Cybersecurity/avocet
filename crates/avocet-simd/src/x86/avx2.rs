//! AVX2 forms of the kernels whose work fills 256-bit registers: SAD of 16-wide blocks two
//! rows at a time, and SATD of 16-wide blocks (four 4x4 blocks per 16-lane vector).

use super::load::Block;
use core::arch::x86_64::*;

#[target_feature(enable = "avx2")]
#[inline]
fn hsum64(v: __m256i) -> u32 {
    let s = _mm_add_epi64(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
    (_mm_cvtsi128_si64(s) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(s, s))) as u32
}

#[target_feature(enable = "avx2")]
fn sad16_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 16, h), Block::new(b, sb, 16, h));
    let mut acc = _mm256_setzero_si256();
    let mut r = 0;
    while r + 2 <= h {
        acc = _mm256_add_epi64(acc, _mm256_sad_epu8(a.y16x2(r), b.y16x2(r)));
        r += 2;
    }
    let mut total = hsum64(acc);
    if r < h {
        let s = _mm_sad_epu8(a.x16(r), b.x16(r));
        total += (_mm_cvtsi128_si64(s) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(s, s))) as u32;
    }
    total
}

#[target_feature(enable = "avx2")]
fn sad16_x4_body(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 16, h);
    let b = b.map(|b| Block::new(b, sb, 16, h));
    let mut acc = [_mm256_setzero_si256(); 4];
    let mut tail = [0u32; 4];
    let mut r = 0;
    while r + 2 <= h {
        let va = a.y16x2(r);
        for k in 0..4 {
            acc[k] = _mm256_add_epi64(acc[k], _mm256_sad_epu8(va, b[k].y16x2(r)));
        }
        r += 2;
    }
    if r < h {
        for k in 0..4 {
            let s = _mm_sad_epu8(a.x16(r), b[k].x16(r));
            tail[k] = (_mm_cvtsi128_si64(s) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(s, s))) as u32;
        }
    }
    core::array::from_fn(|k| hsum64(acc[k]) + tail[k])
}

pub fn sad16(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    // SAFETY: reachable only through the AVX2 table, built for a CPU that has AVX2
    // (`Isa::available`).
    unsafe { sad16_body(a, sa, b, sb, h) }
}

pub fn sad16_x4(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: as `sad16`.
    unsafe { sad16_x4_body(a, sa, b, sb, h) }
}

/// Each 4x4 block of `v` (lane groups of 4 i16 in four vectors) transposed.
#[target_feature(enable = "avx2")]
#[inline]
pub fn transpose(v: [__m256i; 4]) -> [__m256i; 4] {
    let (t0, t1) = (_mm256_unpacklo_epi16(v[0], v[1]), _mm256_unpacklo_epi16(v[2], v[3]));
    let (t2, t3) = (_mm256_unpackhi_epi16(v[0], v[1]), _mm256_unpackhi_epi16(v[2], v[3]));
    let (u0, u1) = (_mm256_unpacklo_epi32(t0, t1), _mm256_unpackhi_epi32(t0, t1));
    let (u2, u3) = (_mm256_unpacklo_epi32(t2, t3), _mm256_unpackhi_epi32(t2, t3));
    [
        _mm256_unpacklo_epi64(u0, u2),
        _mm256_unpackhi_epi64(u0, u2),
        _mm256_unpacklo_epi64(u1, u3),
        _mm256_unpackhi_epi64(u1, u3),
    ]
}

/// SATD lanes of four side-by-side 4x4 blocks' differences (one 16x4 strip).
#[target_feature(enable = "avx2")]
#[inline]
fn quad(d: [__m256i; 4]) -> __m256i {
    let (s01, t01) = (_mm256_add_epi16(d[0], d[1]), _mm256_sub_epi16(d[0], d[1]));
    let (s23, t23) = (_mm256_add_epi16(d[2], d[3]), _mm256_sub_epi16(d[2], d[3]));
    let v = [
        _mm256_add_epi16(s01, s23),
        _mm256_sub_epi16(s01, s23),
        _mm256_add_epi16(t01, t23),
        _mm256_sub_epi16(t01, t23),
    ];
    let c = transpose(v);
    let (s, t) = (_mm256_add_epi16(c[0], c[1]), _mm256_sub_epi16(c[0], c[1]));
    let (u, w) = (_mm256_add_epi16(c[2], c[3]), _mm256_sub_epi16(c[2], c[3]));
    let m0 = _mm256_max_epu16(_mm256_abs_epi16(s), _mm256_abs_epi16(u));
    let m1 = _mm256_max_epu16(_mm256_abs_epi16(t), _mm256_abs_epi16(w));
    _mm256_madd_epi16(_mm256_add_epi16(m0, m1), _mm256_set1_epi16(1))
}

/// SATD lanes of the 16x4 strip at row `y` of `a` minus `b`.
#[target_feature(enable = "avx2")]
#[inline]
fn strip(a: &Block, b: &Block, y: usize) -> __m256i {
    quad(core::array::from_fn(|r| {
        let wa = _mm256_cvtepu8_epi16(a.x16(y + r));
        _mm256_sub_epi16(wa, _mm256_cvtepu8_epi16(b.x16(y + r)))
    }))
}

#[target_feature(enable = "avx2")]
#[inline]
fn hsum32(v: __m256i) -> u32 {
    let s = _mm_add_epi32(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
    let s = _mm_add_epi32(s, _mm_unpackhi_epi64(s, s));
    _mm_cvtsi128_si32(_mm_add_epi32(s, _mm_shuffle_epi32::<0b01>(s))) as u32
}

#[target_feature(enable = "avx2")]
fn satd16_rows(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 16, h), Block::new(b, sb, 16, h));
    let mut total = _mm256_setzero_si256();
    for y in (0..h).step_by(4) {
        total = _mm256_add_epi32(total, strip(&a, &b, y));
    }
    hsum32(total)
}

/// `satd16_rows` at a height known when compiled: the block's row checks fold away.
#[target_feature(enable = "avx2")]
fn satd16_fixed<const H: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 16, H), Block::new(b, sb, 16, H));
    let mut total = _mm256_setzero_si256();
    for q in 0..H / 4 {
        total = _mm256_add_epi32(total, strip(&a, &b, 4 * q));
    }
    hsum32(total)
}

#[target_feature(enable = "avx2")]
fn satd16_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    match h {
        16 => satd16_fixed::<16>(a, sa, b, sb),
        8 => satd16_fixed::<8>(a, sa, b, sb),
        _ => satd16_rows(a, sa, b, sb, h),
    }
}

pub fn satd(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    if w != 16 {
        return super::sse41::satd(a, sa, b, sb, w, h);
    }
    assert!(h.is_multiple_of(4), "SATD block height {h}");
    // SAFETY: as `sad16`.
    unsafe { satd16_body(a, sa, b, sb, h) }
}
