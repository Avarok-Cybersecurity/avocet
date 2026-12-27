//! Sum and sum of squares of a macroblock's samples: `psadbw` against zero, and `pmaddwd` of
//! the widened samples with themselves. SSE2 throughout, so the AVX2 table shares it.

use super::load::Block;
use core::arch::x86_64::*;

#[target_feature(enable = "sse2")]
fn mb_sums_body(p: &[u8], stride: usize) -> [u32; 2] {
    let p = Block::new(p, stride, 16, 16);
    let zero = _mm_setzero_si128();
    // Two u64 lanes; four i32 lanes, each at most 64 squares: 64 * 255^2 < 2^31.
    let (mut sum, mut squares) = (zero, zero);
    for r in 0..16 {
        let v = p.x16(r);
        let (lo, hi) = (_mm_unpacklo_epi8(v, zero), _mm_unpackhi_epi8(v, zero));
        sum = _mm_add_epi64(sum, _mm_sad_epu8(v, zero));
        squares = _mm_add_epi32(squares, _mm_add_epi32(_mm_madd_epi16(lo, lo), _mm_madd_epi16(hi, hi)));
    }
    let sum = _mm_add_epi64(sum, _mm_unpackhi_epi64(sum, sum));
    let pairs = _mm_add_epi32(squares, _mm_shuffle_epi32::<0b01_00_11_10>(squares));
    let all = _mm_add_epi32(pairs, _mm_shuffle_epi32::<0b10_11_00_01>(pairs));
    [_mm_cvtsi128_si32(sum) as u32, _mm_cvtsi128_si32(all) as u32]
}

pub fn mb_sums(p: &[u8], stride: usize) -> [u32; 2] {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    unsafe { mb_sums_body(p, stride) }
}
