//! The interpolation filters in AVX2. Why each `unsafe` block is sound: see the parent module.

use super::head;
use super::x86::{V16, avx2, pair};
use core::arch::x86_64::*;

/// One interpolation filter's six middle taps, ready for both directions.
#[derive(Clone, Copy)]
pub struct Taps {
    /// Tap pairs halved (every tap is even), for sums of 8-bit samples in 16 bits.
    narrow: [__m256i; 3],
    /// Tap pairs as they are, for sums of 16-bit samples in 32 bits.
    wide: [__m256i; 3],
}

impl Taps {
    /// From a row of the specification's regular filter, whose outer taps are zero.
    pub fn new(t: &[i16; 8]) -> Taps {
        let half = |i: usize| (t[i] / 2) as i8 as u8 as i16;
        Taps {
            narrow: [1, 3, 5].map(|i| avx2!(_mm256_set1_epi16(half(i) | (half(i + 1) << 8)))),
            wide: [1, 3, 5].map(|i| pair(t[i], t[i + 1])),
        }
    }
}

/// Horizontal filter, Round2 by 3, of eight samples from each of two rows; both slices start two
/// samples left of the first output.
#[inline(always)]
pub fn filter_h(a: &[u8], b: &[u8], t: &Taps) -> V16 {
    let (a, b): (&[u8; 16], &[u8; 16]) = (head(a), head(b));
    let v = avx2!(_mm256_loadu2_m128i(b.as_ptr().cast(), a.as_ptr().cast()));
    let pick = |k: i8| {
        let m: [i8; 16] = core::array::from_fn(|i| k + (i / 2 + i % 2) as i8);
        avx2!(_mm256_shuffle_epi8(
            v,
            _mm256_broadcastsi128_si256(_mm_loadu_si128(m.as_ptr().cast()))
        ))
    };
    let p = [0, 2, 4].map(pick);
    let m = |i: usize| avx2!(_mm256_maddubs_epi16(p[i], t.narrow[i]));
    V16(m(1)).add(V16(m(0))).add(V16(m(2))).add(V16::splat(2)).shr::<2>()
}

/// Vertical filter, Round2 by 7, of six rows of sixteen samples (a row in two parts of eight).
#[inline(always)]
pub fn filter_v(r: [(&[u8], &[u8]); 6], t: &Taps) -> V16 {
    let v = r.map(|(a, b)| {
        let (a, b): (&[u8; 8], &[u8; 8]) = (head(a), head(b));
        avx2!(_mm256_set_epi64x(0, i64::from_le_bytes(*b), 0, i64::from_le_bytes(*a)))
    });
    let m = |i: usize| {
        avx2!(_mm256_maddubs_epi16(
            _mm256_unpacklo_epi8(v[2 * i], v[2 * i + 1]),
            t.narrow[i]
        ))
    };
    V16(m(1)).add(V16(m(0))).add(V16(m(2))).add(V16::splat(32)).shr::<6>()
}

/// Vertical filter, Round2 by 11, of six rows the horizontal filter made.
#[inline(always)]
pub fn filter_v16(r: [V16; 6], t: &Taps) -> V16 {
    let sum = |v: [__m256i; 3]| {
        let m = |i: usize| avx2!(_mm256_madd_epi16(v[i], t.wide[i]));
        let s = avx2!(_mm256_add_epi32(_mm256_add_epi32(m(0), m(1)), m(2)));
        avx2!(_mm256_srai_epi32::<11>(_mm256_add_epi32(s, _mm256_set1_epi32(1 << 10))))
    };
    let lo = sum([0, 2, 4].map(|i| r[i].lo16(r[i + 1]).0));
    let hi = sum([0, 2, 4].map(|i| r[i].hi16(r[i + 1]).0));
    V16(avx2!(_mm256_packs_epi32(lo, hi)))
}
