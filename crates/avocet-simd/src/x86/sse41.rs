//! SSE4.1 SAD (`psadbw`) and SATD (the 4x4 Hadamard, two blocks per 8-lane vector: rows
//! transformed vertically lane by lane, each block transposed with unpacks, the first
//! horizontal butterfly lane by lane and the last folded into max(|a|, |c|)).

use super::load::Block;
use core::arch::x86_64::*;

#[target_feature(enable = "sse4.1")]
#[inline]
fn hsum64(v: __m128i) -> u32 {
    (_mm_cvtsi128_si64(v) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(v, v))) as u32
}

#[target_feature(enable = "sse4.1")]
fn sad16_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 16, h), Block::new(b, sb, 16, h));
    let mut acc = _mm_setzero_si128();
    for r in 0..h {
        acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x16(r), b.x16(r)));
    }
    hsum64(acc)
}

#[target_feature(enable = "sse4.1")]
fn sad8_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 8, h), Block::new(b, sb, 8, h));
    let mut acc = _mm_setzero_si128();
    for r in 0..h {
        acc = _mm_add_epi64(acc, _mm_sad_epu8(a.x8(r), b.x8(r)));
    }
    hsum64(acc)
}

#[target_feature(enable = "sse4.1")]
fn sad_x4_body<const W: usize>(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, W, h);
    let b = b.map(|b| Block::new(b, sb, W, h));
    let mut acc = [_mm_setzero_si128(); 4];
    for r in 0..h {
        let va = if W == 16 { a.x16(r) } else { a.x8(r) };
        for k in 0..4 {
            let vb = if W == 16 { b[k].x16(r) } else { b[k].x8(r) };
            acc[k] = _mm_add_epi64(acc[k], _mm_sad_epu8(va, vb));
        }
    }
    acc.map(|v| hsum64(v))
}

pub fn sad16(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    // SAFETY: reachable only through the SSE4.1 (or AVX2) table, built for a CPU that has
    // SSE4.1 (`Isa::available`).
    unsafe { sad16_body(a, sa, b, sb, h) }
}

pub fn sad8(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    // SAFETY: as `sad16`.
    unsafe { sad8_body(a, sa, b, sb, h) }
}

pub fn sad16_x4(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: as `sad16`.
    unsafe { sad_x4_body::<16>(a, sa, b, sb, h) }
}

pub fn sad8_x4(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    // SAFETY: as `sad16`.
    unsafe { sad_x4_body::<8>(a, sa, b, sb, h) }
}

/// Each 4x4 block of `v` (lanes 0-3 and 4-7 of four vectors of i16) transposed.
#[target_feature(enable = "sse4.1")]
#[inline]
pub fn transpose(v: [__m128i; 4]) -> [__m128i; 4] {
    let (t0, t1) = (_mm_unpacklo_epi16(v[0], v[1]), _mm_unpacklo_epi16(v[2], v[3]));
    let (t2, t3) = (_mm_unpackhi_epi16(v[0], v[1]), _mm_unpackhi_epi16(v[2], v[3]));
    let (u0, u1) = (_mm_unpacklo_epi32(t0, t1), _mm_unpackhi_epi32(t0, t1));
    let (u2, u3) = (_mm_unpacklo_epi32(t2, t3), _mm_unpackhi_epi32(t2, t3));
    [
        _mm_unpacklo_epi64(u0, u2),
        _mm_unpackhi_epi64(u0, u2),
        _mm_unpacklo_epi64(u1, u3),
        _mm_unpackhi_epi64(u1, u3),
    ]
}

/// The SATD lanes (summing to the SATD) of two side-by-side 4x4 blocks' differences.
#[target_feature(enable = "sse4.1")]
#[inline]
fn pair(d: [__m128i; 4]) -> __m128i {
    let (s01, t01) = (_mm_add_epi16(d[0], d[1]), _mm_sub_epi16(d[0], d[1]));
    let (s23, t23) = (_mm_add_epi16(d[2], d[3]), _mm_sub_epi16(d[2], d[3]));
    let v = [
        _mm_add_epi16(s01, s23),
        _mm_sub_epi16(s01, s23),
        _mm_add_epi16(t01, t23),
        _mm_sub_epi16(t01, t23),
    ];
    let c = transpose(v);
    let (s, t) = (_mm_add_epi16(c[0], c[1]), _mm_sub_epi16(c[0], c[1]));
    let (u, w) = (_mm_add_epi16(c[2], c[3]), _mm_sub_epi16(c[2], c[3]));
    let m0 = _mm_max_epu16(_mm_abs_epi16(s), _mm_abs_epi16(u));
    let m1 = _mm_max_epu16(_mm_abs_epi16(t), _mm_abs_epi16(w));
    // At most 2 x 4080 per lane: the u16 sum is exact; widen to i32 pairs.
    _mm_madd_epi16(_mm_add_epi16(m0, m1), _mm_set1_epi16(1))
}

#[target_feature(enable = "sse4.1")]
#[inline]
fn diff8(a: __m128i, b: __m128i) -> __m128i {
    _mm_sub_epi16(_mm_cvtepu8_epi16(a), _mm_cvtepu8_epi16(b))
}

#[target_feature(enable = "sse4.1")]
#[inline]
fn hsum32(v: __m128i) -> u32 {
    let v = _mm_add_epi32(v, _mm_unpackhi_epi64(v, v));
    let v = _mm_add_epi32(v, _mm_shuffle_epi32::<0b01>(v));
    _mm_cvtsi128_si32(v) as u32
}

/// SATD lanes of the Wx4 strip at row `y` of `a` minus `b`; a macro so that it expands in place.
macro_rules! strip {
    ($w:expr, $a:expr, $b:expr, $y:expr) => {{
        let (a, b, y): (&Block, &Block, usize) = (&$a, &$b, $y);
        match $w {
            16 => {
                let lo = pair(core::array::from_fn(|r| diff8(a.x16(y + r), b.x16(y + r))));
                let hi = pair(core::array::from_fn(|r| {
                    let (va, vb) = (a.x16(y + r), b.x16(y + r));
                    diff8(_mm_srli_si128::<8>(va), _mm_srli_si128::<8>(vb))
                }));
                _mm_add_epi32(lo, hi)
            }
            8 => pair(core::array::from_fn(|r| diff8(a.x8(y + r), b.x8(y + (r ^ 1))))),
            _ => pair(core::array::from_fn(|r| diff8(a.x4(y + r), b.x4(y + r)))),
        }
    }};
}

#[target_feature(enable = "sse4.1")]
fn satd_rows<const W: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, W, h), Block::new(b, sb, W, h));
    let mut total = _mm_setzero_si128();
    for y in (0..h).step_by(4) {
        total = _mm_add_epi32(total, strip!(W, a, b, y));
    }
    hsum32(total)
}

/// `satd_rows` at a height known when compiled: the block's row checks fold away.
#[target_feature(enable = "sse4.1")]
fn satd_fixed<const W: usize, const H: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, W, H), Block::new(b, sb, W, H));
    let mut total = _mm_setzero_si128();
    for q in 0..H / 4 {
        total = _mm_add_epi32(total, strip!(W, a, b, 4 * q));
    }
    hsum32(total)
}

#[target_feature(enable = "sse4.1")]
fn satd_body(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    match (w, h) {
        (16, 16) => satd_fixed::<16, 16>(a, sa, b, sb),
        (16, 8) => satd_fixed::<16, 8>(a, sa, b, sb),
        (8, 16) => satd_fixed::<8, 16>(a, sa, b, sb),
        (8, 8) => satd_fixed::<8, 8>(a, sa, b, sb),
        (8, 4) => satd_fixed::<8, 4>(a, sa, b, sb),
        (4, 8) => satd_fixed::<4, 8>(a, sa, b, sb),
        (4, 4) => satd_fixed::<4, 4>(a, sa, b, sb),
        (16, _) => satd_rows::<16>(a, sa, b, sb, h),
        (8, _) => satd_rows::<8>(a, sa, b, sb, h),
        (4, _) => satd_rows::<4>(a, sa, b, sb, h),
        _ => panic!("SATD block width {w}"),
    }
}

#[target_feature(enable = "sse4.1")]
fn satd4x4_body(s: &[u8; 16], p: &[u8; 16]) -> u32 {
    let (s, p) = (Block::new(s, 4, 4, 4), Block::new(p, 4, 4, 4));
    hsum32(pair(core::array::from_fn(|r| diff8(s.x4(r), p.x4(r)))))
}

pub fn satd(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    assert!(h.is_multiple_of(4), "SATD block height {h}");
    // SAFETY: as `sad16`.
    unsafe { satd_body(a, sa, b, sb, w, h) }
}

pub fn satd4x4(s: &[u8; 16], p: &[u8; 16]) -> u32 {
    // SAFETY: as `sad16`.
    unsafe { satd4x4_body(s, p) }
}

/// Prediction sample n is `v[t[n]]` (t[n] < 48): `pshufb` on each 16-byte third of `v`, with
/// the lanes whose index falls in another third zeroed (bit 7 set) and the three ORed.
#[target_feature(enable = "sse4.1")]
#[inline]
fn gather(v: &[__m128i; 3], t: &[u8; 16]) -> __m128i {
    let i0 = Block::new(t, 16, 16, 1).x16(0);
    let (i1, i2) = (_mm_sub_epi8(i0, _mm_set1_epi8(16)), _mm_sub_epi8(i0, _mm_set1_epi8(32)));
    let last = _mm_set1_epi8(15);
    let a = _mm_shuffle_epi8(v[0], _mm_or_si128(i0, _mm_cmpgt_epi8(i0, last)));
    let b = _mm_shuffle_epi8(v[1], _mm_or_si128(i1, _mm_cmpgt_epi8(i1, last)));
    _mm_or_si128(_mm_or_si128(a, b), _mm_shuffle_epi8(v[2], i2))
}

/// Rows 0..3 of two 4x4 blocks (16 bytes each, raster) as `pair`'s four vectors of u8 widened:
/// block `a` in lanes 0-3, block `b` in lanes 4-7.
#[target_feature(enable = "sse4.1")]
#[inline]
fn rows2(a: __m128i, b: __m128i) -> [__m128i; 4] {
    let (lo, hi) = (_mm_unpacklo_epi32(a, b), _mm_unpackhi_epi32(a, b));
    [
        _mm_cvtepu8_epi16(lo),
        _mm_cvtepu8_epi16(_mm_srli_si128::<8>(lo)),
        _mm_cvtepu8_epi16(hi),
        _mm_cvtepu8_epi16(_mm_srli_si128::<8>(hi)),
    ]
}

#[target_feature(enable = "sse4.1")]
fn intra4x4_satd_body(s: &[u8; 16], v: &[u8; 48], taps: &[[u8; 16]; 9]) -> [u32; 9] {
    let vb = Block::new(v, 16, 16, 3);
    let table = [vb.x16(0), vb.x16(1), vb.x16(2)];
    let sv = Block::new(s, 16, 16, 1).x16(0);
    let src = rows2(sv, sv);
    let mut out = [0u32; 9];
    // Modes in pairs, two blocks per vector; the ninth is paired with itself.
    for k in 0..5 {
        let (m0, m1) = (2 * k, (2 * k + 1).min(8));
        let p = rows2(gather(&table, &taps[m0]), gather(&table, &taps[m1]));
        let d = [
            _mm_sub_epi16(src[0], p[0]),
            _mm_sub_epi16(src[1], p[1]),
            _mm_sub_epi16(src[2], p[2]),
            _mm_sub_epi16(src[3], p[3]),
        ];
        let lanes = pair(d);
        let sums = _mm_hadd_epi32(lanes, lanes);
        out[m0] = _mm_cvtsi128_si32(sums) as u32;
        out[m1] = _mm_extract_epi32::<1>(sums) as u32;
    }
    out
}

pub fn intra4x4_satd(s: &[u8; 16], v: &[u8; 48], taps: &[[u8; 16]; 9]) -> [u32; 9] {
    // SAFETY: as `sad16`.
    unsafe { intra4x4_satd_body(s, v, taps) }
}
