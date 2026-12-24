//! SAD of 16- and 8-wide blocks: absolute differences accumulated into u16 lanes.

use super::load;
use core::arch::aarch64::*;

/// Rows a block may have: each u16 lane gathers two absolute differences per row.
const MAX_ROWS: usize = 128;

#[target_feature(enable = "neon")]
fn sad16_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let mut acc = vdupq_n_u16(0);
    for r in 0..h {
        let (va, vb) = (load::q(a, r * sa), load::q(b, r * sb));
        acc = vabal_u8(acc, vget_low_u8(va), vget_low_u8(vb));
        acc = vabal_high_u8(acc, va, vb);
    }
    vaddlvq_u16(acc)
}

#[target_feature(enable = "neon")]
fn sad8_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let mut acc = vdupq_n_u16(0);
    for r in 0..h {
        acc = vabal_u8(acc, load::d(a, r * sa), load::d(b, r * sb));
    }
    vaddlvq_u16(acc)
}

pub fn sad16(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    assert!(h <= MAX_ROWS, "SAD of {h} rows");
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { sad16_body(a, sa, b, sb, h) }
}

pub fn sad8(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    assert!(h <= 2 * MAX_ROWS, "SAD of {h} rows");
    // SAFETY: as `sad16`.
    unsafe { sad8_body(a, sa, b, sb, h) }
}
