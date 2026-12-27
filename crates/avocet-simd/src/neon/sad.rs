//! SAD of 16- and 8-wide blocks: absolute differences accumulated into u16 lanes.

use super::load::Block;
use core::arch::aarch64::*;

/// Rows a block may have: each u16 lane gathers at most two absolute differences per row.
const MAX_ROWS: usize = 128;

#[target_feature(enable = "neon")]
fn sad16_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    // Four accumulators, so that consecutive rows do not wait on each other.
    let (a, b) = (Block::new(a, sa, 16, h), Block::new(b, sb, 16, h));
    let mut acc = [vdupq_n_u16(0); 4];
    for r in 0..h {
        let d = vabdq_u8(a.q(r), b.q(r));
        acc[r % 4] = vpadalq_u8(acc[r % 4], d);
    }
    let sum = vaddq_u32(
        vpaddlq_u16(vaddq_u16(acc[0], acc[1])),
        vpaddlq_u16(vaddq_u16(acc[2], acc[3])),
    );
    vaddvq_u32(sum)
}

#[target_feature(enable = "neon")]
fn sad8_body(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let (a, b) = (Block::new(a, sa, 8, h), Block::new(b, sb, 8, h));
    // Two rows per vector, two accumulators.
    let mut acc = [vdupq_n_u16(0); 2];
    let pairs = h / 2;
    for k in 0..pairs {
        let (r0, r1) = (2 * k, 2 * k + 1);
        let d = vabdq_u8(vcombine_u8(a.d(r0), a.d(r1)), vcombine_u8(b.d(r0), b.d(r1)));
        acc[k % 2] = vpadalq_u8(acc[k % 2], d);
    }
    if h % 2 == 1 {
        acc[0] = vabal_u8(acc[0], a.d(h - 1), b.d(h - 1));
    }
    vaddvq_u32(vaddq_u32(vpaddlq_u16(acc[0]), vpaddlq_u16(acc[1])))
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

#[target_feature(enable = "neon")]
fn sad16_x4_body(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 16, h);
    let b = b.map(|b| Block::new(b, sb, 16, h));
    let mut acc = [vdupq_n_u16(0); 4];
    for r in 0..h {
        let va = a.q(r);
        for k in 0..4 {
            acc[k] = vpadalq_u8(acc[k], vabdq_u8(va, b[k].q(r)));
        }
    }
    acc.map(|v| vaddlvq_u16(v))
}

#[target_feature(enable = "neon")]
fn sad8_x4_body(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 8, h);
    let b = b.map(|b| Block::new(b, sb, 8, h));
    let mut acc = [vdupq_n_u16(0); 4];
    for r in 0..h {
        let va = a.d(r);
        for k in 0..4 {
            acc[k] = vabal_u8(acc[k], va, b[k].d(r));
        }
    }
    acc.map(|v| vaddlvq_u16(v))
}

pub fn sad16_x4(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    assert!(h <= MAX_ROWS, "SAD of {h} rows");
    // SAFETY: as `sad16`.
    unsafe { sad16_x4_body(a, sa, b, sb, h) }
}

pub fn sad8_x4(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    assert!(h <= MAX_ROWS, "SAD of {h} rows");
    // SAFETY: as `sad16`.
    unsafe { sad8_x4_body(a, sa, b, sb, h) }
}

/// One block against four predictions that are each the rounded-up average of two blocks.
#[target_feature(enable = "neon")]
fn sad_avg16_x4_body(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 16, h);
    let b = b.map(|p| p.map(|b| Block::new(b, sb, 16, h)));
    let mut acc = [vdupq_n_u16(0); 4];
    for r in 0..h {
        let va = a.q(r);
        for k in 0..4 {
            let pred = vrhaddq_u8(b[k][0].q(r), b[k][1].q(r));
            acc[k] = vpadalq_u8(acc[k], vabdq_u8(va, pred));
        }
    }
    acc.map(|v| vaddlvq_u16(v))
}

#[target_feature(enable = "neon")]
fn sad_avg8_x4_body(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
    let a = Block::new(a, sa, 8, h);
    let b = b.map(|p| p.map(|b| Block::new(b, sb, 8, h)));
    let mut acc = [vdupq_n_u16(0); 4];
    for r in 0..h {
        let va = a.d(r);
        for k in 0..4 {
            acc[k] = vabal_u8(acc[k], va, vrhadd_u8(b[k][0].d(r), b[k][1].d(r)));
        }
    }
    acc.map(|v| vaddlvq_u16(v))
}

pub fn sad_avg16_x4(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
    assert!(h <= MAX_ROWS, "SAD of {h} rows");
    // SAFETY: as `sad16`.
    unsafe { sad_avg16_x4_body(a, sa, b, sb, h) }
}

pub fn sad_avg8_x4(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
    assert!(h <= MAX_ROWS, "SAD of {h} rows");
    // SAFETY: as `sad16`.
    unsafe { sad_avg8_x4_body(a, sa, b, sb, h) }
}
