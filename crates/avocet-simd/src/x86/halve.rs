//! The 2x2 box average (`HalveFn`): each source row's pair sums by `maddubs` with weights of
//! one (at most 510, so it never saturates), the two rows' sums added, `(s + 2) >> 2`, and
//! packed. The SSE4.1 table takes 16 outputs a step, AVX2 32. The last step of a row ends at
//! its last output and rewrites a few outputs with the same values; a row narrower than a
//! step goes to the narrower kernel, and below 16 outputs it is scalar.

use crate::halve_rows::{rows, tail};
use core::arch::x86_64::*;

/// `(s + 2) >> 2` in 16 bits of outputs x..x + 8, from 16 samples of each row.
#[inline]
#[target_feature(enable = "sse4.1")]
fn eight(r0: &[u8], r1: &[u8], x: usize) -> __m128i {
    let (a, b) = (&r0[2 * x..2 * x + 16], &r1[2 * x..2 * x + 16]);
    // SAFETY: `a` is 16 readable bytes; loadu needs no alignment.
    let a = unsafe { _mm_loadu_si128(a.as_ptr().cast()) };
    // SAFETY: as `a`.
    let b = unsafe { _mm_loadu_si128(b.as_ptr().cast()) };
    let ones = _mm_set1_epi8(1);
    let s = _mm_add_epi16(_mm_maddubs_epi16(a, ones), _mm_maddubs_epi16(b, ones));
    _mm_srli_epi16::<2>(_mm_add_epi16(s, _mm_set1_epi16(1)))
}

/// The same of outputs x..x + 16, from 32 samples of each row, in 128-bit lane order.
#[inline]
#[target_feature(enable = "avx2")]
fn sixteen(r0: &[u8], r1: &[u8], x: usize) -> __m256i {
    let (a, b) = (&r0[2 * x..2 * x + 32], &r1[2 * x..2 * x + 32]);
    // SAFETY: `a` is 32 readable bytes; loadu needs no alignment.
    let a = unsafe { _mm256_loadu_si256(a.as_ptr().cast()) };
    // SAFETY: as `a`.
    let b = unsafe { _mm256_loadu_si256(b.as_ptr().cast()) };
    let ones = _mm256_set1_epi8(1);
    let s = _mm256_add_epi16(_mm256_maddubs_epi16(a, ones), _mm256_maddubs_epi16(b, ones));
    _mm256_srli_epi16::<2>(_mm256_add_epi16(s, _mm256_set1_epi16(1)))
}

#[target_feature(enable = "sse4.1")]
fn row16(out: &mut [u8], r0: &[u8], r1: &[u8]) {
    let w = out.len();
    if w < 16 {
        return tail(out, r0, r1, 0);
    }
    let mut x = 0;
    loop {
        let v = _mm_packus_epi16(eight(r0, r1, x), eight(r0, r1, x + 8));
        let to = &mut out[x..x + 16];
        // SAFETY: `to` is 16 writable bytes; storeu needs no alignment.
        unsafe { _mm_storeu_si128(to.as_mut_ptr().cast(), v) };
        if x + 16 >= w {
            break;
        }
        x = (x + 16).min(w - 16);
    }
}

#[target_feature(enable = "avx2")]
fn row32(out: &mut [u8], r0: &[u8], r1: &[u8]) {
    let w = out.len();
    let mut x = 0;
    loop {
        // Packing interleaves the lanes: outputs 0-7, 16-23, 8-15, 24-31; the permute restores
        // their order.
        let v = _mm256_packus_epi16(sixteen(r0, r1, x), sixteen(r0, r1, x + 16));
        let v = _mm256_permute4x64_epi64::<0b11_01_10_00>(v);
        let to = &mut out[x..x + 32];
        // SAFETY: `to` is 32 writable bytes; storeu needs no alignment.
        unsafe { _mm256_storeu_si256(to.as_mut_ptr().cast(), v) };
        if x + 32 >= w {
            break;
        }
        x = (x + 32).min(w - 32);
    }
}

pub fn halve_sse41(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    rows(dst, ds, src, ss, w, h, |out, r0, r1| {
        // SAFETY: reachable only through the SSE4.1 and AVX2 tables, built for a CPU that has
        // SSE4.1 (`Isa::available`).
        unsafe { row16(out, r0, r1) }
    });
}

pub fn halve_avx2(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    rows(dst, ds, src, ss, w, h, |out, r0, r1| {
        if out.len() >= 32 {
            // SAFETY: reachable only through the AVX2 table, built for a CPU that has AVX2.
            unsafe { row32(out, r0, r1) }
        } else {
            // SAFETY: the AVX2 table is built only where SSE4.1 is present as well.
            unsafe { row16(out, r0, r1) }
        }
    });
}
