//! The sum of absolute 8x8 Hadamard coefficients of a macroblock's residual, over its four 8x8
//! blocks: one block per 128-bit lane, two side by side in AVX2.
//!
//! The order and signs of the coefficients do not change the sum, so the stages are taken in the
//! cheapest order. For the last one, |a + b| + |a - b| = 2 max(|a|, |b|).
//!
//! Bounds: before the last stage a coefficient is at most 32 * 255 = 8160, so the four maxima
//! added in a lane, at most 32640, fit i16.

use super::load::Block;
use super::sse41::hsum32;
use core::arch::x86_64::*;

/// `sum(d)`, from the eight rows of residuals `d` of the blocks in each lane: the sums before the
/// doubling of the last stage, in i32 lanes.
macro_rules! lanes {
    ($name:ident, $feature:literal, $v:ident, $add:ident, $sub:ident, $abs:ident, $max:ident,
     $lo16:ident, $hi16:ident, $lo32:ident, $hi32:ident, $lo64:ident, $hi64:ident, $madd:ident, $ones:ident) => {
        mod $name {
            use super::*;

            /// Two stages, over rows 0..4 and rows 4..8.
            #[target_feature(enable = $feature)]
            #[inline]
            fn two_stages(x: [$v; 8]) -> [$v; 8] {
                let (s0, d0) = ($add(x[0], x[1]), $sub(x[0], x[1]));
                let (s1, d1) = ($add(x[2], x[3]), $sub(x[2], x[3]));
                let (s2, d2) = ($add(x[4], x[5]), $sub(x[4], x[5]));
                let (s3, d3) = ($add(x[6], x[7]), $sub(x[6], x[7]));
                [
                    $add(s0, s1),
                    $add(d0, d1),
                    $sub(s0, s1),
                    $sub(d0, d1),
                    $add(s2, s3),
                    $add(d2, d3),
                    $sub(s2, s3),
                    $sub(d2, d3),
                ]
            }

            /// The stage between rows 0..4 and rows 4..8.
            #[target_feature(enable = $feature)]
            #[inline]
            fn across([a, b, c, d, e, f, g, h]: [$v; 8]) -> [$v; 8] {
                [
                    $add(a, e),
                    $add(b, f),
                    $add(c, g),
                    $add(d, h),
                    $sub(a, e),
                    $sub(b, f),
                    $sub(c, g),
                    $sub(d, h),
                ]
            }

            /// Each lane's 8x8 block transposed.
            #[target_feature(enable = $feature)]
            #[inline]
            fn transpose([a, b, c, d, e, f, g, h]: [$v; 8]) -> [$v; 8] {
                let (ab, cd) = (($lo16(a, b), $hi16(a, b)), ($lo16(c, d), $hi16(c, d)));
                let (ef, gh) = (($lo16(e, f), $hi16(e, f)), ($lo16(g, h), $hi16(g, h)));
                let (p0, p1) = ($lo32(ab.0, cd.0), $hi32(ab.0, cd.0));
                let (p2, p3) = ($lo32(ab.1, cd.1), $hi32(ab.1, cd.1));
                let (q0, q1) = ($lo32(ef.0, gh.0), $hi32(ef.0, gh.0));
                let (q2, q3) = ($lo32(ef.1, gh.1), $hi32(ef.1, gh.1));
                [
                    $lo64(p0, q0),
                    $hi64(p0, q0),
                    $lo64(p1, q1),
                    $hi64(p1, q1),
                    $lo64(p2, q2),
                    $hi64(p2, q2),
                    $lo64(p3, q3),
                    $hi64(p3, q3),
                ]
            }

            #[target_feature(enable = $feature)]
            #[inline]
            pub fn sum(d: [$v; 8]) -> $v {
                let [a, b, c, d, e, f, g, h] = two_stages(transpose(across(two_stages(d))));
                let (ae, bf) = ($max($abs(a), $abs(e)), $max($abs(b), $abs(f)));
                let (cg, dh) = ($max($abs(c), $abs(g)), $max($abs(d), $abs(h)));
                $madd($add($add(ae, bf), $add(cg, dh)), $ones(1))
            }
        }
    };
}

#[rustfmt::skip]
lanes!(
    lanes1, "sse4.1", __m128i, _mm_add_epi16, _mm_sub_epi16, _mm_abs_epi16, _mm_max_epi16,
    _mm_unpacklo_epi16, _mm_unpackhi_epi16, _mm_unpacklo_epi32, _mm_unpackhi_epi32,
    _mm_unpacklo_epi64, _mm_unpackhi_epi64, _mm_madd_epi16, _mm_set1_epi16
);
#[rustfmt::skip]
lanes!(
    lanes2, "avx2", __m256i, _mm256_add_epi16, _mm256_sub_epi16, _mm256_abs_epi16, _mm256_max_epi16,
    _mm256_unpacklo_epi16, _mm256_unpackhi_epi16, _mm256_unpacklo_epi32, _mm256_unpackhi_epi32,
    _mm256_unpacklo_epi64, _mm256_unpackhi_epi64, _mm256_madd_epi16, _mm256_set1_epi16
);

#[target_feature(enable = "sse4.1")]
fn body_sse41(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    let mut total = _mm_setzero_si128();
    for (y, x) in [(0, 0), (0, 8), (8, 0), (8, 8)] {
        let (s, p) = (Block::new(&src[x..], 16, 8, 16), Block::new(&pred[x..], 16, 8, 16));
        let d = core::array::from_fn(|r| _mm_sub_epi16(_mm_cvtepu8_epi16(s.x8(y + r)), _mm_cvtepu8_epi16(p.x8(y + r))));
        total = _mm_add_epi32(total, lanes1::sum(d));
    }
    2 * hsum32(total)
}

#[target_feature(enable = "avx2")]
fn body_avx2(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    let (s, p) = (Block::new(src, 16, 16, 16), Block::new(pred, 16, 16, 16));
    let [upper, lower] = [0, 8].map(|y| {
        lanes2::sum(core::array::from_fn(|r| {
            _mm256_sub_epi16(_mm256_cvtepu8_epi16(s.x16(y + r)), _mm256_cvtepu8_epi16(p.x16(y + r)))
        }))
    });
    let total = _mm256_add_epi32(upper, lower);
    2 * hsum32(_mm_add_epi32(
        _mm256_castsi256_si128(total),
        _mm256_extracti128_si256::<1>(total),
    ))
}

pub fn sum_sse41(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    // SAFETY: reachable only through the table of an ISA with SSE4.1, built for a CPU that has
    // it (`Isa::available`).
    unsafe { body_sse41(src, pred) }
}

pub fn sum_avx2(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    // SAFETY: as `sum_sse41`, for AVX2.
    unsafe { body_avx2(src, pred) }
}
