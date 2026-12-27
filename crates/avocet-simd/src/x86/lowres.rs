//! The lookahead's intra cost: the least SATD of an 8x8 block against its DC, vertical and
//! horizontal predictions, from one Hadamard transform of the block.
//!
//! SATD is the sum over 4x4 blocks of |H (src - pred) H^T|, halved, and H is linear. A flat
//! prediction's transform is not zero in the first coefficient only (16 dc), a vertical one's
//! in the first row only (4 H top), a horizontal one's in the first column only (4 H left).
//! So the three sums differ from the block's own in those coefficients alone.
//!
//! Bounds: a coefficient of samples is at most 16 * 255 = 4080 and less a prediction's at most
//! 8160, so four of them fit the i16 lanes they are added in.

use super::load::Block;
use super::sse41::{hsum32, transpose};
use core::arch::x86_64::*;

/// The 4-point Hadamard transform, lane by lane; the first output is the sum.
#[target_feature(enable = "sse4.1")]
#[inline]
fn hadamard([a, b, c, d]: [__m128i; 4]) -> [__m128i; 4] {
    let (s, t) = (_mm_add_epi16(a, b), _mm_sub_epi16(a, b));
    let (u, v) = (_mm_add_epi16(c, d), _mm_sub_epi16(c, d));
    [
        _mm_add_epi16(s, u),
        _mm_add_epi16(t, v),
        _mm_sub_epi16(s, u),
        _mm_sub_epi16(t, v),
    ]
}

/// The coefficients of the prediction that repeats the edge `e`: vector k holds coefficient k
/// of its first four samples in lane 0 and of its last four in lane 4, and zeros.
#[target_feature(enable = "sse4.1")]
#[inline]
fn edge(e: &[u8; 8]) -> [__m128i; 4] {
    let (v, z) = (_mm_cvtepu8_epi16(Block::new(e, 8, 8, 1).x8(0)), _mm_setzero_si128());
    let [a, b, c, d] = hadamard(transpose([v, z, z, z]));
    [
        _mm_slli_epi16::<2>(a),
        _mm_slli_epi16::<2>(b),
        _mm_slli_epi16::<2>(c),
        _mm_slli_epi16::<2>(d),
    ]
}

/// |x - p|, lane by lane.
#[target_feature(enable = "sse4.1")]
#[inline]
fn off(x: __m128i, p: __m128i) -> __m128i {
    _mm_abs_epi16(_mm_sub_epi16(x, p))
}

#[target_feature(enable = "sse4.1")]
#[inline]
fn wide(v: __m128i) -> __m128i {
    _mm_madd_epi16(v, _mm_set1_epi16(1))
}

#[target_feature(enable = "sse4.1")]
fn intra_body(src: &[u8; 64], dc: u8, top: Option<&[u8; 8]>, left: Option<&[u8; 8]>) -> u32 {
    let s = Block::new(src, 8, 8, 8);
    let zero = _mm_setzero_si128();
    let flat = _mm_set1_epi64x(16 * i64::from(dc));
    let above = match top {
        Some(e) => edge(e),
        None => [zero; 4],
    };
    // The first column's coefficients, one half per strip.
    let beside = match left {
        Some(e) => transpose(edge(e))[0],
        None => zero,
    };
    let beside = [_mm_unpacklo_epi64(beside, beside), _mm_unpackhi_epi64(beside, beside)];
    let (mut d, mut v, mut h) = (zero, zero, zero);
    for (y, side) in beside.into_iter().enumerate() {
        // `x[c]` holds coefficient (r, c) of the strip's two blocks in lanes r and 4 + r.
        let x = hadamard(transpose(hadamard([
            _mm_cvtepu8_epi16(s.x8(4 * y)),
            _mm_cvtepu8_epi16(s.x8(4 * y + 1)),
            _mm_cvtepu8_epi16(s.x8(4 * y + 2)),
            _mm_cvtepu8_epi16(s.x8(4 * y + 3)),
        ])));
        let rest = _mm_add_epi16(
            _mm_add_epi16(_mm_abs_epi16(x[1]), _mm_abs_epi16(x[2])),
            _mm_abs_epi16(x[3]),
        );
        d = _mm_add_epi32(d, wide(_mm_add_epi16(rest, off(x[0], flat))));
        h = _mm_add_epi32(h, wide(_mm_add_epi16(rest, off(x[0], side))));
        let v01 = _mm_add_epi16(off(x[0], above[0]), off(x[1], above[1]));
        let v23 = _mm_add_epi16(off(x[2], above[2]), off(x[3], above[3]));
        v = _mm_add_epi32(v, wide(_mm_add_epi16(v01, v23)));
    }
    let mut best = hsum32(d);
    if top.is_some() {
        best = best.min(hsum32(v));
    }
    if left.is_some() {
        best = best.min(hsum32(h));
    }
    best / 2
}

pub fn intra(src: &[u8; 64], dc: u8, top: Option<&[u8; 8]>, left: Option<&[u8; 8]>) -> u32 {
    // SAFETY: reachable only through the table of an ISA with SSE4.1, built for a CPU that has
    // it (`Isa::available`).
    unsafe { intra_body(src, dc, top, left) }
}
