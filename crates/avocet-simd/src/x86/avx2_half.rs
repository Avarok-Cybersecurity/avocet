//! A row of the three half-sample planes (`HalfRowFn`), 32 columns at a time. The last step
//! of a row starts where it ends at the row's last column and rewrites a few columns with the
//! same values.

use super::load::{Six, put_y8, put_y16};
use core::arch::x86_64::*;

/// The 6-tap sums (8-241, 8-242) of six byte vectors in 16 bits, as the low and the high half
/// of each 128-bit lane. A pair's sum is at most 40 x 255: `maddubs` never saturates.
#[inline]
#[target_feature(enable = "avx2")]
fn tap8(p: [__m256i; 6]) -> [__m256i; 2] {
    // The weights of the interleaved pairs (e, f), (g, h) and (i, j).
    let ef = _mm256_set1_epi16(i16::from_le_bytes([1, -5i8 as u8]));
    let gh = _mm256_set1_epi16(i16::from_le_bytes([20, 20]));
    let ij = _mm256_set1_epi16(i16::from_le_bytes([-5i8 as u8, 1]));
    let lo = _mm256_add_epi16(
        _mm256_add_epi16(
            _mm256_maddubs_epi16(_mm256_unpacklo_epi8(p[0], p[1]), ef),
            _mm256_maddubs_epi16(_mm256_unpacklo_epi8(p[2], p[3]), gh),
        ),
        _mm256_maddubs_epi16(_mm256_unpacklo_epi8(p[4], p[5]), ij),
    );
    let hi = _mm256_add_epi16(
        _mm256_add_epi16(
            _mm256_maddubs_epi16(_mm256_unpackhi_epi8(p[0], p[1]), ef),
            _mm256_maddubs_epi16(_mm256_unpackhi_epi8(p[2], p[3]), gh),
        ),
        _mm256_maddubs_epi16(_mm256_unpackhi_epi8(p[4], p[5]), ij),
    );
    [lo, hi]
}

/// `clip((t + 16) >> 5)` of `tap8`'s halves, in column order.
#[inline]
#[target_feature(enable = "avx2")]
fn round8([lo, hi]: [__m256i; 2]) -> __m256i {
    let half = _mm256_set1_epi16(16);
    _mm256_packus_epi16(
        _mm256_srai_epi16::<5>(_mm256_add_epi16(lo, half)),
        _mm256_srai_epi16::<5>(_mm256_add_epi16(hi, half)),
    )
}

/// `(j1 + 512) >> 10` of 16 columns, j1 the 6-tap sum (8-247) of `m`: vertical sums, within
/// -2550..=10710, so that each symmetric pair's sum fits 16 bits.
#[inline]
#[target_feature(enable = "avx2")]
fn centre(m: [__m256i; 6]) -> __m256i {
    let outer = _mm256_add_epi16(m[0], m[5]);
    let inner = _mm256_add_epi16(m[1], m[4]);
    let near = _mm256_add_epi16(m[2], m[3]);
    let one = _mm256_set1_epi16(1);
    let away = _mm256_set1_epi32(i32::from_le_bytes([1, 0, 0xfb, 0xff])); // 1, -5
    let close = _mm256_set1_epi32(20 | 512 << 16);
    let lo = _mm256_add_epi32(
        _mm256_madd_epi16(_mm256_unpacklo_epi16(outer, inner), away),
        _mm256_madd_epi16(_mm256_unpacklo_epi16(near, one), close),
    );
    let hi = _mm256_add_epi32(
        _mm256_madd_epi16(_mm256_unpackhi_epi16(outer, inner), away),
        _mm256_madd_epi16(_mm256_unpackhi_epi16(near, one), close),
    );
    _mm256_packs_epi32(_mm256_srai_epi32::<10>(lo), _mm256_srai_epi32::<10>(hi))
}

#[target_feature(enable = "avx2")]
fn half_row_body(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]) {
    let n = v.len();
    let (h, c, mid) = (&mut h[..n], &mut c[..n], &mut mid[..n]);
    let above = Six::new(rows, n);
    let mut x = 0;
    loop {
        let t = tap8(above.y8(x));
        put_y8(v, x, round8(t));
        put_y16(mid, x, _mm256_permute2x128_si256::<0x20>(t[0], t[1]));
        put_y16(mid, x + 16, _mm256_permute2x128_si256::<0x31>(t[0], t[1]));
        if x + 32 >= n {
            break;
        }
        x = (x + 32).min(n - 32);
    }
    let (line, mid) = (Six::shifted(&rows[2][..n]), Six::shifted(mid));
    let n = n - 5;
    let mut x = 0;
    loop {
        put_y8(h, 2 + x, round8(tap8(line.y8(x))));
        let j = _mm256_packus_epi16(centre(mid.y16(x)), centre(mid.y16(x + 16)));
        put_y8(c, 2 + x, _mm256_permute4x64_epi64::<0b11_01_10_00>(j));
        if x + 32 >= n {
            break;
        }
        x = (x + 32).min(n - 32);
    }
}

pub fn half_row(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]) {
    // SAFETY: reachable only through the AVX2 table, built for a CPU that has AVX2
    // (`Isa::available`).
    unsafe { half_row_body(h, v, c, mid, rows) }
}
