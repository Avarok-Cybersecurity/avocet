//! The 2x2 box average (`HalveFn`): the first row's pair sums by `vpaddl`, the second row's
//! added by `vpadal`, then `vrshrn` by 2, which is exactly `(s + 2) >> 2` narrowed (s is at
//! most 1020). 16 outputs a step, or two overlapping steps of 8 in a row narrower than 16;
//! the last step ends at the row's last output and rewrites a few with the same values. A
//! row narrower than 8 is scalar.

use crate::halve_rows::{rows, tail};
use core::arch::aarch64::*;

/// Outputs x..x + 8, from 16 samples of each row.
#[inline]
#[target_feature(enable = "neon")]
fn eight(r0: &[u8], r1: &[u8], x: usize) -> uint8x8_t {
    let (a, b) = (&r0[2 * x..2 * x + 16], &r1[2 * x..2 * x + 16]);
    // SAFETY: `a` is 16 readable bytes; vld1q_u8 needs no alignment.
    let a = unsafe { vld1q_u8(a.as_ptr()) };
    // SAFETY: as `a`.
    let b = unsafe { vld1q_u8(b.as_ptr()) };
    vrshrn_n_u16::<2>(vpadalq_u8(vpaddlq_u8(a), b))
}

#[inline]
#[target_feature(enable = "neon")]
fn put8(out: &mut [u8], x: usize, v: uint8x8_t) {
    let to = &mut out[x..x + 8];
    // SAFETY: `to` is 8 writable bytes.
    unsafe { vst1_u8(to.as_mut_ptr(), v) };
}

#[target_feature(enable = "neon")]
fn row(out: &mut [u8], r0: &[u8], r1: &[u8]) {
    let w = out.len();
    if w < 8 {
        return tail(out, r0, r1, 0);
    }
    if w < 16 {
        put8(out, 0, eight(r0, r1, 0));
        put8(out, w - 8, eight(r0, r1, w - 8));
        return;
    }
    let mut x = 0;
    loop {
        let v = vcombine_u8(eight(r0, r1, x), eight(r0, r1, x + 8));
        let to = &mut out[x..x + 16];
        // SAFETY: `to` is 16 writable bytes.
        unsafe { vst1q_u8(to.as_mut_ptr(), v) };
        if x + 16 >= w {
            break;
        }
        x = (x + 16).min(w - 16);
    }
}

pub fn halve(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    rows(dst, ds, src, ss, w, h, |out, r0, r1| {
        // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
        unsafe { row(out, r0, r1) }
    });
}
