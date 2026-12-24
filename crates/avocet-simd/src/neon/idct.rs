//! Reconstruction of a 4x4 block in i32 lanes: the 1-D inverse (8-338..8-345) on the
//! transposed rows, transpose, the 1-D inverse again, a rounding shift by 6 (exactly
//! (r + 32) >> 6), the prediction added and a saturating narrow to u8 (Clip1).

use super::load::{Block, BlockMut};
use core::arch::aarch64::*;

#[target_feature(enable = "neon")]
#[inline]
fn transpose(v: [int32x4_t; 4]) -> [int32x4_t; 4] {
    let a = vtrnq_s32(v[0], v[1]);
    let b = vtrnq_s32(v[2], v[3]);
    [
        vcombine_s32(vget_low_s32(a.0), vget_low_s32(b.0)),
        vcombine_s32(vget_low_s32(a.1), vget_low_s32(b.1)),
        vcombine_s32(vget_high_s32(a.0), vget_high_s32(b.0)),
        vcombine_s32(vget_high_s32(a.1), vget_high_s32(b.1)),
    ]
}

#[target_feature(enable = "neon")]
#[inline]
fn inverse(d: [int32x4_t; 4]) -> [int32x4_t; 4] {
    let (e0, e1) = (vaddq_s32(d[0], d[2]), vsubq_s32(d[0], d[2]));
    let e2 = vsubq_s32(vshrq_n_s32::<1>(d[1]), d[3]);
    let e3 = vaddq_s32(d[1], vshrq_n_s32::<1>(d[3]));
    [
        vaddq_s32(e0, e3),
        vaddq_s32(e1, e2),
        vsubq_s32(e1, e2),
        vsubq_s32(e0, e3),
    ]
}

#[target_feature(enable = "neon")]
fn body(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]) {
    let p = Block::new(pred, ps, 4, 4);
    let mut out = BlockMut::new(dst, ds, 4, 4);
    let rows: [int32x4_t; 4] = core::array::from_fn(|i| {
        let r: &[i32; 4] = d[4 * i..4 * i + 4].try_into().expect("4 coefficients");
        // SAFETY: `r` is 4 readable i32; vld1q_s32 needs no alignment.
        unsafe { vld1q_s32(r.as_ptr()) }
    });
    let h = inverse(transpose(inverse(transpose(rows))));
    for (y, row) in h.iter().enumerate() {
        let r = vrshrq_n_s32::<6>(*row);
        let pw = vreinterpretq_s32_u32(vmovl_u16(vget_low_u16(vmovl_u8(p.s(y)))));
        let v = vqmovun_s32(vaddq_s32(r, pw));
        out.put_s(y, vqmovn_u16(vcombine_u16(v, v)));
    }
}

pub fn idct4x4_add(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { body(dst, ds, pred, ps, d) }
}
