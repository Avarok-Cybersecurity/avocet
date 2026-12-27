//! SAD of one block against four predictions that are each the rounded-up average of two
//! blocks (`pavgb` into `psadbw`), without building any of them.

use super::load::Block;
use core::arch::x86_64::*;

type Pairs<'a> = [[&'a [u8]; 2]; 4];

#[target_feature(enable = "sse4.1")]
#[inline]
fn hsum(v: __m128i) -> u32 {
    (_mm_cvtsi128_si64(v) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(v, v))) as u32
}

#[target_feature(enable = "avx2")]
fn wide_avx2(a: &[u8], sa: usize, b: Pairs, sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 16, h);
    let b = b.map(|p| p.map(|b| Block::new(b, sb, 16, h)));
    let mut acc = [_mm256_setzero_si256(); 4];
    let mut r = 0;
    while r + 2 <= h {
        let va = a.y16x2(r);
        for k in 0..4 {
            let pred = _mm256_avg_epu8(b[k][0].y16x2(r), b[k][1].y16x2(r));
            acc[k] = _mm256_add_epi64(acc[k], _mm256_sad_epu8(va, pred));
        }
        r += 2;
    }
    let mut out = acc.map(|v| {
        hsum(_mm_add_epi64(
            _mm256_castsi256_si128(v),
            _mm256_extracti128_si256::<1>(v),
        ))
    });
    if r < h {
        for k in 0..4 {
            out[k] += hsum(_mm_sad_epu8(a.x16(r), _mm_avg_epu8(b[k][0].x16(r), b[k][1].x16(r))));
        }
    }
    out
}

#[target_feature(enable = "sse4.1")]
fn body<const W: usize>(a: &[u8], sa: usize, b: Pairs, sb: usize, h: usize) -> [u32; 4] {
    let row = |p: &Block, r: usize| if W == 16 { p.x16(r) } else { p.x8(r) };
    let a = Block::new(a, sa, W, h);
    let b = b.map(|p| p.map(|b| Block::new(b, sb, W, h)));
    let mut acc = [_mm_setzero_si128(); 4];
    for r in 0..h {
        let va = row(&a, r);
        for k in 0..4 {
            let pred = _mm_avg_epu8(row(&b[k][0], r), row(&b[k][1], r));
            acc[k] = _mm_add_epi64(acc[k], _mm_sad_epu8(va, pred));
        }
    }
    acc.map(|v| hsum(v))
}

pub fn wide16_avx2(a: &[u8], sa: usize, b: Pairs, sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: reachable only through the AVX2 table, built for a CPU that has AVX2
    // (`Isa::available`).
    unsafe { wide_avx2(a, sa, b, sb, h) }
}

pub fn wide16(a: &[u8], sa: usize, b: Pairs, sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: reachable only through the tables of a CPU that has SSE4.1 (`Isa::available`).
    unsafe { body::<16>(a, sa, b, sb, h) }
}

pub fn wide8(a: &[u8], sa: usize, b: Pairs, sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: as `wide16`.
    unsafe { body::<8>(a, sa, b, sb, h) }
}
