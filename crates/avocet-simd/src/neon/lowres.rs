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

use super::load::{Block, array8};
use super::satd::transpose;
use core::arch::aarch64::*;

/// The 4-point Hadamard transform, lane by lane; the first output is the sum.
#[target_feature(enable = "neon")]
#[inline]
fn hadamard([a, b, c, d]: [int16x8_t; 4]) -> [int16x8_t; 4] {
    let (s, t) = (vaddq_s16(a, b), vsubq_s16(a, b));
    let (u, v) = (vaddq_s16(c, d), vsubq_s16(c, d));
    [vaddq_s16(s, u), vaddq_s16(t, v), vsubq_s16(s, u), vsubq_s16(t, v)]
}

#[target_feature(enable = "neon")]
#[inline]
fn widen(v: uint8x8_t) -> int16x8_t {
    vreinterpretq_s16_u16(vmovl_u8(v))
}

/// The coefficients of the prediction that repeats the edge `e`: vector k holds coefficient k
/// of its first four samples in lane 0 and of its last four in lane 4, and zeros.
#[target_feature(enable = "neon")]
#[inline]
fn edge(e: &[u8; 8]) -> [int16x8_t; 4] {
    let z = vdupq_n_s16(0);
    let [a, b, c, d] = hadamard(transpose([widen(array8(e)), z, z, z]));
    [
        vshlq_n_s16::<2>(a),
        vshlq_n_s16::<2>(b),
        vshlq_n_s16::<2>(c),
        vshlq_n_s16::<2>(d),
    ]
}

#[target_feature(enable = "neon")]
fn intra_body(src: &[u8; 64], dc: u8, top: Option<&[u8; 8]>, left: Option<&[u8; 8]>) -> u32 {
    let s = Block::new(src, 8, 8, 8);
    let zero = vdupq_n_s16(0);
    let flat = vreinterpretq_s16_u64(vdupq_n_u64(16 * u64::from(dc)));
    let above = match top {
        Some(e) => edge(e),
        None => [zero; 4],
    };
    // The first column's coefficients, one half per strip.
    let beside = match left {
        Some(e) => transpose(edge(e))[0],
        None => zero,
    };
    let (upper, lower) = (vget_low_s16(beside), vget_high_s16(beside));
    let beside = [vcombine_s16(upper, upper), vcombine_s16(lower, lower)];
    let (mut d, mut v, mut h) = (vdupq_n_s32(0), vdupq_n_s32(0), vdupq_n_s32(0));
    for (y, side) in beside.into_iter().enumerate() {
        // `x[c]` holds coefficient (r, c) of the strip's two blocks in lanes r and 4 + r.
        let x = hadamard(transpose(hadamard([
            widen(s.d(4 * y)),
            widen(s.d(4 * y + 1)),
            widen(s.d(4 * y + 2)),
            widen(s.d(4 * y + 3)),
        ])));
        let rest = vaddq_s16(vaddq_s16(vabsq_s16(x[1]), vabsq_s16(x[2])), vabsq_s16(x[3]));
        d = vpadalq_s16(d, vabaq_s16(rest, x[0], flat));
        h = vpadalq_s16(h, vabaq_s16(rest, x[0], side));
        let v01 = vabaq_s16(vabdq_s16(x[0], above[0]), x[1], above[1]);
        v = vpadalq_s16(v, vabaq_s16(vabaq_s16(v01, x[2], above[2]), x[3], above[3]));
    }
    let mut best = vaddvq_s32(d);
    if top.is_some() {
        best = best.min(vaddvq_s32(v));
    }
    if left.is_some() {
        best = best.min(vaddvq_s32(h));
    }
    best as u32 / 2
}

pub fn intra(src: &[u8; 64], dc: u8, top: Option<&[u8; 8]>, left: Option<&[u8; 8]>) -> u32 {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { intra_body(src, dc, top, left) }
}
