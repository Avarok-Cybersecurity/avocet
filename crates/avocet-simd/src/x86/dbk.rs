//! The edge filters on 16 sample sets at once, one set per byte lane (8.7.2.3, 8.7.2.4), as
//! the NEON form (`neon/deblock.rs`): thresholds by absolute differences (`psubusb` both
//! ways) and lane masks, the bS < 4 updates in u8 lanes with saturating clips and the delta
//! in i16, the bS = 4 averages widened to u16; each lane takes its segment's filter.

use crate::EdgeFilter;
use core::arch::x86_64::*;

/// One edge's thresholds and per-lane choices.
#[derive(Clone, Copy, Debug)]
pub struct Lanes {
    alpha: __m128i,
    beta: __m128i,
    alpha4: __m128i,
    tc0: __m128i,
    normal: __m128i,
    strong: __m128i,
    any_normal: bool,
    any_strong: bool,
}

/// The 16 bytes of an array.
#[inline(always)]
pub fn array16(a: &[u8; 16]) -> __m128i {
    // SAFETY: `a` is 16 readable bytes; loadu needs no alignment (SSE2, baseline on x86_64).
    unsafe { _mm_loadu_si128(a.as_ptr().cast()) }
}

/// Lane k is in segment k / 4 (luma) or (k % 8) / 2 (chroma: Cb in lanes 0-7, Cr in 8-15).
#[inline(always)]
fn segment(k: usize, chroma: bool) -> usize {
    if chroma { (k % 8) / 2 } else { k / 4 }
}

/// The thresholds and lane choices of `f`.
#[target_feature(enable = "sse4.1")]
pub fn lanes(f: &EdgeFilter, chroma: bool) -> Lanes {
    let pick = |g: fn(&EdgeFilter, usize) -> u8| array16(&core::array::from_fn(|k| g(f, segment(k, chroma))));
    Lanes {
        alpha: _mm_set1_epi8(f.alpha as i8),
        beta: _mm_set1_epi8(f.beta as i8),
        alpha4: _mm_set1_epi8(((f.alpha >> 2) + 2) as i8),
        tc0: pick(|f, s| f.tc0[s]),
        normal: pick(|f, s| if (1..=3).contains(&f.bs[s]) { 0xFF } else { 0 }),
        strong: pick(|f, s| if f.bs[s] == 4 { 0xFF } else { 0 }),
        any_normal: f.bs.iter().any(|b| (1..=3).contains(b)),
        any_strong: f.bs.contains(&4),
    }
}

/// 0xFF where |a - b| < t (unsigned).
#[target_feature(enable = "sse4.1")]
#[inline]
fn lt(a: __m128i, b: __m128i, t: __m128i) -> __m128i {
    let abd = _mm_or_si128(_mm_subs_epu8(a, b), _mm_subs_epu8(b, a));
    let ge = _mm_cmpeq_epi8(_mm_subs_epu8(t, abd), _mm_setzero_si128());
    _mm_andnot_si128(ge, _mm_set1_epi8(-1))
}

/// Lane-wise `if m { a } else { b }`.
#[target_feature(enable = "sse4.1")]
#[inline]
fn sel(m: __m128i, a: __m128i, b: __m128i) -> __m128i {
    _mm_blendv_epi8(b, a, m)
}

/// The two halves of `v` widened to u16.
#[target_feature(enable = "sse4.1")]
#[inline]
fn wide(v: __m128i) -> [__m128i; 2] {
    [_mm_cvtepu8_epi16(v), _mm_unpackhi_epi8(v, _mm_setzero_si128())]
}

/// p0 + delta and q0 - delta, delta = Clip3(-tc, tc, ((q0 - p0) * 4 + p1 - q1 + 4) >> 3),
/// clipped to 0..=255 (8-467..8-469); `tc` 0 leaves a lane unchanged.
#[target_feature(enable = "sse4.1")]
#[inline]
fn delta(p1: __m128i, p0: __m128i, q0: __m128i, q1: __m128i, tc: __m128i) -> (__m128i, __m128i) {
    let (p1, p0, q0, q1, tc) = (wide(p1), wide(p0), wide(q0), wide(q1), wide(tc));
    let mut out = [[_mm_setzero_si128(); 2]; 2];
    for h in 0..2 {
        let d = _mm_slli_epi16::<2>(_mm_sub_epi16(q0[h], p0[h]));
        let v = _mm_srai_epi16::<3>(_mm_add_epi16(
            _mm_add_epi16(d, _mm_sub_epi16(p1[h], q1[h])),
            _mm_set1_epi16(4),
        ));
        let v = _mm_max_epi16(_mm_min_epi16(v, tc[h]), _mm_sub_epi16(_mm_setzero_si128(), tc[h]));
        out[0][h] = _mm_add_epi16(p0[h], v);
        out[1][h] = _mm_sub_epi16(q0[h], v);
    }
    (
        _mm_packus_epi16(out[0][0], out[0][1]),
        _mm_packus_epi16(out[1][0], out[1][1]),
    )
}

/// (x + 2^(s-1)) >> s of the two u16 halves, narrowed.
#[target_feature(enable = "sse4.1")]
#[inline]
fn round(x: [__m128i; 2], s: i32) -> __m128i {
    let r = |v: __m128i| _mm_srl_epi16(_mm_add_epi16(v, _mm_set1_epi16(1 << (s - 1))), _mm_cvtsi32_si128(s));
    _mm_packus_epi16(r(x[0]), r(x[1]))
}

/// The bS = 4 values (8-471..8-480): p2', p1', p0', the p0' used where ap or the |p0 - q0|
/// limit fails, then the same for q.
#[target_feature(enable = "sse4.1")]
#[inline]
fn strong(v: &[__m128i; 8]) -> [__m128i; 8] {
    let w: [[__m128i; 2]; 8] = core::array::from_fn(|i| wide(v[i]));
    let [p3, p2, p1, p0, q0, q1, q2, q3] = w;
    let add = |a: __m128i, b: __m128i| _mm_add_epi16(a, b);
    let tp = both(|h| add(add(p1[h], p0[h]), q0[h]));
    let tq = both(|h| add(add(q1[h], q0[h]), p0[h]));
    let three = |a: __m128i| add(_mm_slli_epi16::<1>(a), a);
    let two = |a: __m128i| _mm_slli_epi16::<1>(a);
    [
        round(both(|h| add(add(two(p3[h]), three(p2[h])), tp[h])), 3),
        round(both(|h| add(tp[h], p2[h])), 2),
        round(both(|h| add(two(tp[h]), add(p2[h], q1[h]))), 3),
        round(both(|h| add(two(p1[h]), add(p0[h], q1[h]))), 2),
        round(both(|h| add(two(q1[h]), add(q0[h], p1[h]))), 2),
        round(both(|h| add(two(tq[h]), add(q2[h], p1[h]))), 3),
        round(both(|h| add(tq[h], q2[h])), 2),
        round(both(|h| add(add(two(q3[h]), three(q2[h])), tq[h])), 3),
    ]
}

/// Both halves of a u16 computation.
#[inline(always)]
fn both(g: impl Fn(usize) -> __m128i) -> [__m128i; 2] {
    [g(0), g(1)]
}

/// Filters the luma sample sets `v` = p3..q3 in place.
#[target_feature(enable = "sse4.1")]
pub fn luma(v: &mut [__m128i; 8], l: &Lanes) {
    let [p3, p2, p1, p0, q0, q1, q2, q3] = *v;
    let and = |a, b| _mm_and_si128(a, b);
    let base = and(lt(p0, q0, l.alpha), and(lt(p1, p0, l.beta), lt(q1, q0, l.beta)));
    let (ap0, aq0) = (lt(p2, p0, l.beta), lt(q2, q0, l.beta));
    let (mut np2, mut np1, mut np0, mut nq0, mut nq1, mut nq2) = (p2, p1, p0, q0, q1, q2);
    if l.any_normal {
        let on = and(base, l.normal);
        let (ap, aq) = (and(ap0, on), and(aq0, on));
        let t0 = and(l.tc0, on);
        // tC = tC0 + ap + aq (8-464); the masks are 0xFF, so subtracting adds one.
        let tc = _mm_sub_epi8(_mm_sub_epi8(t0, ap), aq);
        let avg = _mm_avg_epu8(p0, q0);
        // (a + b) >> 1: the rounded-up average less the carried-out low bit.
        let half = |a: __m128i| _mm_sub_epi8(_mm_avg_epu8(a, avg), and(_mm_xor_si128(a, avg), _mm_set1_epi8(1)));
        let clip = |x: __m128i, c: __m128i| _mm_max_epu8(_mm_min_epu8(x, _mm_adds_epu8(c, t0)), _mm_subs_epu8(c, t0));
        np1 = sel(ap, clip(half(p2), p1), p1);
        nq1 = sel(aq, clip(half(q2), q1), q1);
        (np0, nq0) = delta(p1, p0, q0, q1, tc);
    }
    if l.any_strong {
        let on = and(base, l.strong);
        let small = and(lt(p0, q0, l.alpha4), on);
        let (sp, sq) = (and(ap0, small), and(aq0, small));
        let s = strong(v);
        np2 = sel(sp, s[0], np2);
        np1 = sel(sp, s[1], np1);
        np0 = sel(on, sel(sp, s[2], s[3]), np0);
        nq0 = sel(on, sel(sq, s[5], s[4]), nq0);
        nq1 = sel(sq, s[6], nq1);
        nq2 = sel(sq, s[7], nq2);
    }
    *v = [p3, np2, np1, np0, nq0, nq1, nq2, q3];
}

/// Filters the chroma sample sets `v` = p1..q1 in place (only p0 and q0 change).
#[target_feature(enable = "sse4.1")]
pub fn chroma(v: &mut [__m128i; 4], l: &Lanes) {
    let [p1, p0, q0, q1] = *v;
    let and = |a, b| _mm_and_si128(a, b);
    let base = and(lt(p0, q0, l.alpha), and(lt(p1, p0, l.beta), lt(q1, q0, l.beta)));
    let (mut np0, mut nq0) = (p0, q0);
    if l.any_normal {
        // tC = tC0 + 1 for chroma (8-465).
        let tc = and(_mm_add_epi8(l.tc0, _mm_set1_epi8(1)), and(base, l.normal));
        (np0, nq0) = delta(p1, p0, q0, q1, tc);
    }
    if l.any_strong {
        let on = and(base, l.strong);
        let avg = |a: __m128i, b: __m128i, c: __m128i| {
            let (a, b, c) = (wide(a), wide(b), wide(c));
            let s = |h: usize| _mm_add_epi16(_mm_slli_epi16::<1>(a[h]), _mm_add_epi16(b[h], c[h]));
            round([s(0), s(1)], 2)
        };
        np0 = sel(on, avg(p1, p0, q1), np0);
        nq0 = sel(on, avg(q1, q0, p1), nq0);
    }
    *v = [p1, np0, nq0, q1];
}
