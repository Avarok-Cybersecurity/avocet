//! SATD: the 4x4 Hadamard of the differences, two 4x4 blocks per 8-lane vector. Rows are
//! transformed vertically lane by lane, each block transposed (two `trn` stages), the
//! first horizontal butterfly applied lane by lane, and the last folded into
//! max(|a|, |c|) (|a + c| + |a - c| = 2 max(|a|, |c|)), which also absorbs the halving.

use super::load;
use core::arch::aarch64::*;

/// The SATD of two side-by-side 4x4 blocks given their four rows of differences.
#[target_feature(enable = "neon")]
#[inline]
fn pair(d: [int16x8_t; 4]) -> uint16x8_t {
    {
        let (s01, t01) = (vaddq_s16(d[0], d[1]), vsubq_s16(d[0], d[1]));
        let (s23, t23) = (vaddq_s16(d[2], d[3]), vsubq_s16(d[2], d[3]));
        let (v0, v1) = (vaddq_s16(s01, s23), vsubq_s16(s01, s23));
        let (v2, v3) = (vaddq_s16(t01, t23), vsubq_s16(t01, t23));
        let a = vtrnq_s16(v0, v1);
        let b = vtrnq_s16(v2, v3);
        let c02 = vtrnq_s32(vreinterpretq_s32_s16(a.0), vreinterpretq_s32_s16(b.0));
        let c13 = vtrnq_s32(vreinterpretq_s32_s16(a.1), vreinterpretq_s32_s16(b.1));
        let (c0, c2) = (vreinterpretq_s16_s32(c02.0), vreinterpretq_s16_s32(c02.1));
        let (c1, c3) = (vreinterpretq_s16_s32(c13.0), vreinterpretq_s16_s32(c13.1));
        let (s, t) = (vaddq_s16(c0, c1), vsubq_s16(c0, c1));
        let (u, w) = (vaddq_s16(c2, c3), vsubq_s16(c2, c3));
        let m0 = vmaxq_u16(vreinterpretq_u16_s16(vabsq_s16(s)), vreinterpretq_u16_s16(vabsq_s16(u)));
        let m1 = vmaxq_u16(vreinterpretq_u16_s16(vabsq_s16(t)), vreinterpretq_u16_s16(vabsq_s16(w)));
        vaddq_u16(m0, m1)
    }
}

#[target_feature(enable = "neon")]
#[inline]
fn diff(a: uint8x8_t, b: uint8x8_t) -> int16x8_t {
    vreinterpretq_s16_u16(vsubl_u8(a, b))
}

#[target_feature(enable = "neon")]
fn satd_body(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    let mut total = vdupq_n_u32(0);
    for y in (0..h).step_by(4) {
        let row = |r: usize| ((y + r) * sa, (y + r) * sb);
        let acc = match w {
            16 => {
                let rows: [(uint8x16_t, uint8x16_t); 4] = core::array::from_fn(|r| {
                    let (oa, ob) = row(r);
                    (load::q(a, oa), load::q(b, ob))
                });
                let lo = pair(rows.map(|(x, z)| diff(vget_low_u8(x), vget_low_u8(z))));
                let hi = pair(rows.map(|(x, z)| diff(vget_high_u8(x), vget_high_u8(z))));
                vaddq_u16(lo, hi)
            }
            8 => pair(core::array::from_fn(|r| {
                let (oa, ob) = row(r);
                diff(load::d(a, oa), load::d(b, ob))
            })),
            4 => pair(core::array::from_fn(|r| {
                let (oa, ob) = row(r);
                diff(load::s(a, oa), load::s(b, ob))
            })),
            _ => panic!("SATD block width {w}"),
        };
        total = vpadalq_u16(total, acc);
    }
    vaddvq_u32(total)
}

#[target_feature(enable = "neon")]
fn satd4x4_body(s: &[u8; 16], p: &[u8; 16]) -> u32 {
    let (vs, vp) = (load::q(s, 0), load::q(p, 0));
    // Rows 0 | 1 and 2 | 3 as two 8-lane vectors; the pair kernel wants rows 0..3 of two
    // blocks, so the second block is zero (it adds nothing).
    let lo = vreinterpretq_s16_u16(vsubl_u8(vget_low_u8(vs), vget_low_u8(vp)));
    let hi = vreinterpretq_s16_u16(vsubl_u8(vget_high_u8(vs), vget_high_u8(vp)));
    let z = vdup_n_s16(0);
    let rows = [
        vcombine_s16(vget_low_s16(lo), z),
        vcombine_s16(vget_high_s16(lo), z),
        vcombine_s16(vget_low_s16(hi), z),
        vcombine_s16(vget_high_s16(hi), z),
    ];
    u32::from(vaddvq_u16(pair(rows)))
}

pub fn satd(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    assert!(h.is_multiple_of(4), "SATD block height {h}");
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { satd_body(a, sa, b, sb, w, h) }
}

pub fn satd4x4(s: &[u8; 16], p: &[u8; 16]) -> u32 {
    // SAFETY: as `satd`.
    unsafe { satd4x4_body(s, p) }
}
