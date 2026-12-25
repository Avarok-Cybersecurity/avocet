//! The edge filters on 16 sample sets at once, one set per byte lane (8.7.2.3, 8.7.2.4):
//! thresholds by absolute differences and lane masks, the bS < 4 sample updates in u8 lanes
//! with saturating clips and the delta in i16, the bS = 4 averages widened to u16. Each lane
//! takes the filter of its segment's bS: a lane of bS 0 keeps its samples, one of bS 1-3
//! takes the normal filter, one of bS 4 the strong one; computing both and choosing per lane
//! is exact because no lane reads another.

use super::load::array16;
use crate::EdgeFilter;
use core::arch::aarch64::*;

/// One edge's thresholds and per-lane choices.
#[derive(Clone, Copy, Debug)]
pub struct Lanes {
    alpha: uint8x16_t,
    beta: uint8x16_t,
    /// (alpha >> 2) + 2, the strong filter's limit on |p0 - q0| (8-470).
    alpha4: uint8x16_t,
    tc0: uint8x16_t,
    normal: uint8x16_t,
    strong: uint8x16_t,
    any_normal: bool,
    any_strong: bool,
}

/// Lane k is in segment k / 4 (luma) or (k % 8) / 2 (chroma: Cb in lanes 0-7, Cr in 8-15).
#[inline(always)]
fn segment(k: usize, chroma: bool) -> usize {
    if chroma { (k % 8) / 2 } else { k / 4 }
}

/// The thresholds and lane choices of `f`.
#[target_feature(enable = "neon")]
pub fn lanes(f: &EdgeFilter, chroma: bool) -> Lanes {
    let pick = |g: fn(&EdgeFilter, usize) -> u8| array16(&core::array::from_fn(|k| g(f, segment(k, chroma))));
    Lanes {
        alpha: vdupq_n_u8(f.alpha),
        beta: vdupq_n_u8(f.beta),
        alpha4: vdupq_n_u8((f.alpha >> 2) + 2),
        tc0: pick(|f, s| f.tc0[s]),
        normal: pick(|f, s| if (1..=3).contains(&f.bs[s]) { 0xFF } else { 0 }),
        strong: pick(|f, s| if f.bs[s] == 4 { 0xFF } else { 0 }),
        any_normal: f.bs.iter().any(|b| (1..=3).contains(b)),
        any_strong: f.bs.contains(&4),
    }
}

#[target_feature(enable = "neon")]
#[inline]
fn lt(a: uint8x16_t, b: uint8x16_t, t: uint8x16_t) -> uint8x16_t {
    vcltq_u8(vabdq_u8(a, b), t)
}

/// p0 + delta and q0 - delta, delta = Clip3(-tc, tc, ((q0 - p0) * 4 + p1 - q1 + 4) >> 3),
/// clipped to 0..=255 (8-467..8-469); `tc` 0 leaves a lane unchanged.
#[target_feature(enable = "neon")]
#[inline]
fn delta(p1: uint8x16_t, p0: uint8x16_t, q0: uint8x16_t, q1: uint8x16_t, tc: uint8x16_t) -> (uint8x16_t, uint8x16_t) {
    let half = |p1: uint8x8_t, p0: uint8x8_t, q0: uint8x8_t, q1: uint8x8_t, tc: uint8x8_t| {
        let d = vreinterpretq_s16_u16(vsubl_u8(q0, p0));
        let e = vreinterpretq_s16_u16(vsubl_u8(p1, q1));
        let v = vrshrq_n_s16::<3>(vaddq_s16(vshlq_n_s16::<2>(d), e));
        let t = vreinterpretq_s16_u16(vmovl_u8(tc));
        let v = vmaxq_s16(vminq_s16(v, t), vnegq_s16(t));
        let np0 = vqmovun_s16(vaddq_s16(vreinterpretq_s16_u16(vmovl_u8(p0)), v));
        let nq0 = vqmovun_s16(vsubq_s16(vreinterpretq_s16_u16(vmovl_u8(q0)), v));
        (np0, nq0)
    };
    let (l0, l1) = half(
        vget_low_u8(p1),
        vget_low_u8(p0),
        vget_low_u8(q0),
        vget_low_u8(q1),
        vget_low_u8(tc),
    );
    let (h0, h1) = half(hi8(p1), hi8(p0), hi8(q0), hi8(q1), hi8(tc));
    (vcombine_u8(l0, h0), vcombine_u8(l1, h1))
}

#[target_feature(enable = "neon")]
#[inline]
fn hi8(v: uint8x16_t) -> uint8x8_t {
    vget_high_u8(v)
}

/// The bS = 4 values of one half (8 lanes), 8-471..8-480: p2', p1', p0', the p0' used where
/// ap or the |p0 - q0| limit fails, then the same for q.
#[target_feature(enable = "neon")]
#[inline]
fn strong_half(s: [uint8x8_t; 8]) -> [uint8x8_t; 8] {
    let [p3, p2, p1, p0, q0, q1, q2, q3] = s;
    let tp = vaddw_u8(vaddl_u8(p1, p0), q0);
    let tq = vaddw_u8(vaddl_u8(q1, q0), p0);
    let two = |a: uint8x8_t| vshll_n_u8::<1>(a);
    [
        vrshrn_n_u16::<3>(vaddq_u16(vaddq_u16(two(p3), vmull_u8(p2, vdup_n_u8(3))), tp)),
        vrshrn_n_u16::<2>(vaddw_u8(tp, p2)),
        vrshrn_n_u16::<3>(vaddq_u16(vshlq_n_u16::<1>(tp), vaddl_u8(p2, q1))),
        vrshrn_n_u16::<2>(vaddq_u16(two(p1), vaddl_u8(p0, q1))),
        vrshrn_n_u16::<2>(vaddq_u16(two(q1), vaddl_u8(q0, p1))),
        vrshrn_n_u16::<3>(vaddq_u16(vshlq_n_u16::<1>(tq), vaddl_u8(q2, p1))),
        vrshrn_n_u16::<2>(vaddw_u8(tq, q2)),
        vrshrn_n_u16::<3>(vaddq_u16(vaddq_u16(two(q3), vmull_u8(q2, vdup_n_u8(3))), tq)),
    ]
}

/// Filters the luma sample sets `v` = p3..q3 in place.
#[target_feature(enable = "neon")]
pub fn luma(v: &mut [uint8x16_t; 8], l: &Lanes) {
    let [p3, p2, p1, p0, q0, q1, q2, q3] = *v;
    let base = vandq_u8(lt(p0, q0, l.alpha), vandq_u8(lt(p1, p0, l.beta), lt(q1, q0, l.beta)));
    let (ap0, aq0) = (lt(p2, p0, l.beta), lt(q2, q0, l.beta));
    let (mut np2, mut np1, mut np0, mut nq0, mut nq1, mut nq2) = (p2, p1, p0, q0, q1, q2);
    if l.any_normal {
        let on = vandq_u8(base, l.normal);
        let (ap, aq) = (vandq_u8(ap0, on), vandq_u8(aq0, on));
        let t0 = vandq_u8(l.tc0, on);
        // tC = tC0 + ap + aq (8-464); the masks are 0xFF, so subtracting adds one.
        let tc = vsubq_u8(vsubq_u8(t0, ap), aq);
        let avg = vrhaddq_u8(p0, q0);
        let clip = |x: uint8x16_t, c: uint8x16_t| vmaxq_u8(vminq_u8(x, vqaddq_u8(c, t0)), vqsubq_u8(c, t0));
        np1 = vbslq_u8(ap, clip(vhaddq_u8(p2, avg), p1), p1);
        nq1 = vbslq_u8(aq, clip(vhaddq_u8(q2, avg), q1), q1);
        (np0, nq0) = delta(p1, p0, q0, q1, tc);
    }
    if l.any_strong {
        let on = vandq_u8(base, l.strong);
        let small = vandq_u8(lt(p0, q0, l.alpha4), on);
        let (sp, sq) = (vandq_u8(ap0, small), vandq_u8(aq0, small));
        let lo = strong_half(core::array::from_fn(|i| vget_low_u8(v[i])));
        let hi = strong_half(core::array::from_fn(|i| vget_high_u8(v[i])));
        let s: [uint8x16_t; 8] = core::array::from_fn(|i| vcombine_u8(lo[i], hi[i]));
        np2 = vbslq_u8(sp, s[0], np2);
        np1 = vbslq_u8(sp, s[1], np1);
        np0 = vbslq_u8(on, vbslq_u8(sp, s[2], s[3]), np0);
        nq0 = vbslq_u8(on, vbslq_u8(sq, s[5], s[4]), nq0);
        nq1 = vbslq_u8(sq, s[6], nq1);
        nq2 = vbslq_u8(sq, s[7], nq2);
    }
    *v = [p3, np2, np1, np0, nq0, nq1, nq2, q3];
}

/// Filters the chroma sample sets `v` = p1..q1 in place (only p0 and q0 change).
#[target_feature(enable = "neon")]
pub fn chroma(v: &mut [uint8x16_t; 4], l: &Lanes) {
    let [p1, p0, q0, q1] = *v;
    let base = vandq_u8(lt(p0, q0, l.alpha), vandq_u8(lt(p1, p0, l.beta), lt(q1, q0, l.beta)));
    let (mut np0, mut nq0) = (p0, q0);
    if l.any_normal {
        // tC = tC0 + 1 for chroma (8-465).
        let tc = vandq_u8(vaddq_u8(l.tc0, vdupq_n_u8(1)), vandq_u8(base, l.normal));
        (np0, nq0) = delta(p1, p0, q0, q1, tc);
    }
    if l.any_strong {
        let on = vandq_u8(base, l.strong);
        let avg = |a: uint8x16_t, b: uint8x16_t, c: uint8x16_t| {
            let h = |a: uint8x8_t, b: uint8x8_t, c: uint8x8_t| {
                vrshrn_n_u16::<2>(vaddq_u16(vshll_n_u8::<1>(a), vaddl_u8(b, c)))
            };
            vcombine_u8(
                h(vget_low_u8(a), vget_low_u8(b), vget_low_u8(c)),
                h(vget_high_u8(a), vget_high_u8(b), vget_high_u8(c)),
            )
        };
        np0 = vbslq_u8(on, avg(p1, p0, q1), np0);
        nq0 = vbslq_u8(on, avg(q1, q0, p1), nq0);
    }
    *v = [p1, np0, nq0, q1];
}
