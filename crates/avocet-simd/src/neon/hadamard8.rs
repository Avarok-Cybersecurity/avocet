//! The sum of absolute 8x8 Hadamard coefficients of a macroblock's residual, over its four 8x8
//! blocks.
//!
//! The order and signs of the coefficients do not change the sum, so the stages are taken in the
//! cheapest order. For the last one, |a + b| + |a - b| = 2 max(|a|, |b|).
//!
//! Bounds: before the last stage a coefficient is at most 32 * 255 = 8160, so the four maxima
//! added in a lane, at most 32640, fit i16.

use super::load::Block;
use core::arch::aarch64::*;

/// One stage between rows a and b.
#[target_feature(enable = "neon")]
#[inline]
fn stage(a: int16x8_t, b: int16x8_t) -> (int16x8_t, int16x8_t) {
    (vaddq_s16(a, b), vsubq_s16(a, b))
}

/// Two stages, over rows 0..4 and rows 4..8.
#[target_feature(enable = "neon")]
#[inline]
fn two_stages(x: [int16x8_t; 8]) -> [int16x8_t; 8] {
    let ((s0, d0), (s1, d1)) = (stage(x[0], x[1]), stage(x[2], x[3]));
    let ((s2, d2), (s3, d3)) = (stage(x[4], x[5]), stage(x[6], x[7]));
    let ((a, c), (b, d)) = (stage(s0, s1), stage(d0, d1));
    let ((e, g), (f, h)) = (stage(s2, s3), stage(d2, d3));
    [a, b, c, d, e, f, g, h]
}

#[target_feature(enable = "neon")]
#[inline]
fn zip32(a: int16x8_t, b: int16x8_t) -> (int16x8_t, int16x8_t) {
    let (a, b) = (vreinterpretq_s32_s16(a), vreinterpretq_s32_s16(b));
    (
        vreinterpretq_s16_s32(vzip1q_s32(a, b)),
        vreinterpretq_s16_s32(vzip2q_s32(a, b)),
    )
}

#[target_feature(enable = "neon")]
#[inline]
fn zip64(a: int16x8_t, b: int16x8_t) -> (int16x8_t, int16x8_t) {
    let (a, b) = (vreinterpretq_s64_s16(a), vreinterpretq_s64_s16(b));
    (
        vreinterpretq_s16_s64(vzip1q_s64(a, b)),
        vreinterpretq_s16_s64(vzip2q_s64(a, b)),
    )
}

#[target_feature(enable = "neon")]
#[inline]
fn transpose([a, b, c, d, e, f, g, h]: [int16x8_t; 8]) -> [int16x8_t; 8] {
    let (p0, p1) = zip32(vzip1q_s16(a, b), vzip1q_s16(c, d));
    let (p2, p3) = zip32(vzip2q_s16(a, b), vzip2q_s16(c, d));
    let (q0, q1) = zip32(vzip1q_s16(e, f), vzip1q_s16(g, h));
    let (q2, q3) = zip32(vzip2q_s16(e, f), vzip2q_s16(g, h));
    let ((a, b), (c, d)) = (zip64(p0, q0), zip64(p1, q1));
    let ((e, f), (g, h)) = (zip64(p2, q2), zip64(p3, q3));
    [a, b, c, d, e, f, g, h]
}

#[target_feature(enable = "neon")]
fn body(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    let mut total = vdupq_n_u32(0);
    for (y, x) in [(0, 0), (0, 8), (8, 0), (8, 8)] {
        let (s, p) = (Block::new(&src[x..], 16, 8, 16), Block::new(&pred[x..], 16, 8, 16));
        let d = core::array::from_fn(|r| vreinterpretq_s16_u16(vsubl_u8(s.d(y + r), p.d(y + r))));
        let [a, b, c, d, e, f, g, h] = two_stages(d);
        let ((a, e), (b, f)) = (stage(a, e), stage(b, f));
        let ((c, g), (d, h)) = (stage(c, g), stage(d, h));
        let [a, b, c, d, e, f, g, h] = two_stages(transpose([a, b, c, d, e, f, g, h]));
        let larger = |a, b| vreinterpretq_u16_s16(vmaxq_s16(vabsq_s16(a), vabsq_s16(b)));
        let upper = vaddq_u16(larger(a, e), larger(b, f));
        total = vpadalq_u16(total, vaddq_u16(upper, vaddq_u16(larger(c, g), larger(d, h))));
    }
    2 * vaddvq_u32(total)
}

pub fn sum(src: &[u8; 256], pred: &[u8; 256]) -> u32 {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { body(src, pred) }
}
