//! Residual, forward 4x4 core transform and quantisation of an 8x8 region, two 4x4 blocks
//! per 8-lane i16 vector. Rows are transposed per block, transformed horizontally lane by
//! lane, transposed back and transformed vertically, so each vector ends as one row of both
//! blocks' coefficients (raster order). The transform is exact in i16 (|W| <= 36 x 255);
//! the quantiser multiplies in u32 lanes, where |W| x MF + f stays below 2^32.

use super::load::Block;
use crate::{Quant4, Quant8x8Out};
use core::arch::aarch64::*;

/// Each 4x4 block of `v` (lanes 0-3 and 4-7 of four vectors) transposed.
#[target_feature(enable = "neon")]
#[inline]
pub fn transpose(v: [int16x8_t; 4]) -> [int16x8_t; 4] {
    let a = vtrnq_s16(v[0], v[1]);
    let b = vtrnq_s16(v[2], v[3]);
    let c02 = vtrnq_s32(vreinterpretq_s32_s16(a.0), vreinterpretq_s32_s16(b.0));
    let c13 = vtrnq_s32(vreinterpretq_s32_s16(a.1), vreinterpretq_s32_s16(b.1));
    [
        vreinterpretq_s16_s32(c02.0),
        vreinterpretq_s16_s32(c13.0),
        vreinterpretq_s16_s32(c02.1),
        vreinterpretq_s16_s32(c13.1),
    ]
}

/// The 4-point forward core transform across four vectors, lane by lane.
#[target_feature(enable = "neon")]
#[inline]
pub fn forward(x: [int16x8_t; 4]) -> [int16x8_t; 4] {
    let (s03, d03) = (vaddq_s16(x[0], x[3]), vsubq_s16(x[0], x[3]));
    let (s12, d12) = (vaddq_s16(x[1], x[2]), vsubq_s16(x[1], x[2]));
    [
        vaddq_s16(s03, s12),
        vaddq_s16(vshlq_n_s16::<1>(d03), d12),
        vsubq_s16(s03, s12),
        vsubq_s16(d03, vshlq_n_s16::<1>(d12)),
    ]
}

/// Quantises four lanes: min((|w| x mf + f) >> qbits, cap) with w's sign.
#[target_feature(enable = "neon")]
#[inline]
fn quant4(w: int16x4_t, mf: uint16x4_t, f: uint32x4_t, shift: int32x4_t, cap: uint32x4_t) -> [i32; 4] {
    let mag = vreinterpret_u16_s16(vabs_s16(w));
    let q = vminq_u32(vshlq_u32(vaddq_u32(vmull_u16(mag, mf), f), shift), cap);
    let sign = vmovl_s16(vshr_n_s16::<15>(w));
    let v = vsubq_s32(veorq_s32(vreinterpretq_s32_u32(q), sign), sign);
    let mut out = [0i32; 4];
    // SAFETY: `out` holds the 4 i32 vst1q_s32 writes; no alignment is needed.
    unsafe { vst1q_s32(out.as_mut_ptr(), v) };
    out
}

#[target_feature(enable = "neon")]
fn body(src: &[u8], ss: usize, pred: &[u8], ps: usize, q: &Quant4) -> Quant8x8Out {
    let (s, p) = (Block::new(src, ss, 8, 8), Block::new(pred, ps, 8, 8));
    let mf: [u16; 16] = core::array::from_fn(|k| q.mf[k] as u16);
    let (f, cap) = (vdupq_n_u32(q.f), vdupq_n_u32(q.cap));
    let shift = vdupq_n_s32(-(q.qbits as i32));
    let mut out = ([[0i32; 16]; 4], [0i32; 4]);
    for half in 0..2 {
        let rows: [int16x8_t; 4] = core::array::from_fn(|r| {
            let y = 4 * half + r;
            vreinterpretq_s16_u16(vsubl_u8(s.d(y), p.d(y)))
        });
        let w = forward(transpose(forward(transpose(rows))));
        for (m, row) in w.iter().enumerate() {
            let mfr: [u16; 4] = mf[4 * m..4 * m + 4].try_into().expect("4 multipliers");
            // SAFETY: `mfr` is 4 readable u16; vld1_u16 needs no alignment.
            let mfv = unsafe { vld1_u16(mfr.as_ptr()) };
            let (a, b) = (2 * half, 2 * half + 1);
            out.0[a][4 * m..4 * m + 4].copy_from_slice(&quant4(vget_low_s16(*row), mfv, f, shift, cap));
            out.0[b][4 * m..4 * m + 4].copy_from_slice(&quant4(vget_high_s16(*row), mfv, f, shift, cap));
        }
        out.1[2 * half] = i32::from(vgetq_lane_s16::<0>(w[0]));
        out.1[2 * half + 1] = i32::from(vgetq_lane_s16::<4>(w[0]));
    }
    out
}

pub fn sub_quant8x8(src: &[u8], ss: usize, pred: &[u8], ps: usize, q: &Quant4) -> Quant8x8Out {
    assert!(
        q.mf.iter().all(|&m| m <= 0xFFFF) && q.f < 1 << 31 && q.qbits < 32,
        "quantiser out of range"
    );
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { body(src, ss, pred, ps, q) }
}
