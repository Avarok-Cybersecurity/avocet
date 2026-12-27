//! A row of the three half-sample planes (`HalfRowFn`), 16 columns at a time. The last step
//! of a row starts where it ends at the row's last column and rewrites a few columns with the
//! same values.

use super::load::{Six, put_q8, put_q16};
use core::arch::aarch64::*;

/// `e + j - 5 (f + i) + 20 (g + h)` (8-241, 8-242) from the three pairs' sums; the result
/// fits i16, so wrapping 16-bit arithmetic gives it.
#[inline]
#[target_feature(enable = "neon")]
fn weigh(outer: uint16x8_t, inner: uint16x8_t, near: uint16x8_t) -> int16x8_t {
    vreinterpretq_s16_u16(vmlaq_n_u16(vmlsq_n_u16(outer, inner, 5), near, 20))
}

/// The 6-tap sums of six byte vectors: columns 0-7 and 8-15.
#[inline]
#[target_feature(enable = "neon")]
fn tap8(p: [uint8x16_t; 6]) -> [int16x8_t; 2] {
    let lo = weigh(
        vaddl_u8(vget_low_u8(p[0]), vget_low_u8(p[5])),
        vaddl_u8(vget_low_u8(p[1]), vget_low_u8(p[4])),
        vaddl_u8(vget_low_u8(p[2]), vget_low_u8(p[3])),
    );
    let hi = weigh(
        vaddl_high_u8(p[0], p[5]),
        vaddl_high_u8(p[1], p[4]),
        vaddl_high_u8(p[2], p[3]),
    );
    [lo, hi]
}

/// `clip((t + 16) >> 5)`.
#[inline]
#[target_feature(enable = "neon")]
fn round8([lo, hi]: [int16x8_t; 2]) -> uint8x16_t {
    vqrshrun_high_n_s16::<5>(vqrshrun_n_s16::<5>(lo), hi)
}

/// `clip((j1 + 512) >> 10)` of 8 columns, j1 the 6-tap sum (8-247) of `m`: vertical sums,
/// within -2550..=10710, so that each symmetric pair's sum fits 16 bits.
#[inline]
#[target_feature(enable = "neon")]
fn centre(m: [int16x8_t; 6]) -> uint8x8_t {
    let (outer, inner, near) = (vaddq_s16(m[0], m[5]), vaddq_s16(m[1], m[4]), vaddq_s16(m[2], m[3]));
    let lo = vmlsl_n_s16(vmovl_s16(vget_low_s16(outer)), vget_low_s16(inner), 5);
    let lo = vmlal_n_s16(lo, vget_low_s16(near), 20);
    let hi = vmlsl_high_n_s16(vmovl_high_s16(outer), inner, 5);
    let hi = vmlal_high_n_s16(hi, near, 20);
    vqmovn_u16(vqrshrun_high_n_s32::<10>(vqrshrun_n_s32::<10>(lo), hi))
}

#[target_feature(enable = "neon")]
fn half_row_body(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]) {
    let n = v.len();
    let (h, c, mid) = (&mut h[..n], &mut c[..n], &mut mid[..n]);
    let above = Six::new(rows, n);
    let mut x = 0;
    loop {
        let t = tap8(above.q8(x));
        put_q8(v, x, round8(t));
        put_q16(mid, x, t[0]);
        put_q16(mid, x + 8, t[1]);
        if x + 16 >= n {
            break;
        }
        x = (x + 16).min(n - 16);
    }
    let (line, mid) = (Six::shifted(&rows[2][..n]), Six::shifted(mid));
    let n = n - 5;
    let mut x = 0;
    loop {
        put_q8(h, 2 + x, round8(tap8(line.q8(x))));
        put_q8(c, 2 + x, vcombine_u8(centre(mid.q16(x)), centre(mid.q16(x + 8))));
        if x + 16 >= n {
            break;
        }
        x = (x + 16).min(n - 16);
    }
}

pub fn half_row(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { half_row_body(h, v, c, mid, rows) }
}
