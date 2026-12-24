//! Intra chroma prediction for 4:2:0 (8.3.4.1-8.3.4.4, Table 8-5): 8x8 blocks.

use super::{Edges, plane_sample};

pub type EdgeC = Edges<8, 8>;

pub const DC: u8 = 0;
pub const HORIZONTAL: u8 = 1;
pub const VERTICAL: u8 = 2;
pub const PLANE: u8 = 3;

pub fn allowed(mode: u8, e: &EdgeC) -> bool {
    match mode {
        DC => true,
        HORIZONTAL => e.has_left,
        VERTICAL => e.has_top,
        PLANE => e.has_top && e.has_left && e.has_corner,
        _ => false,
    }
}

/// The 64 prediction samples, row-major (`8 * y + x`). The mode must be `allowed`.
pub fn predict(mode: u8, e: &EdgeC) -> [u8; 64] {
    assert!(allowed(mode, e), "intra chroma mode {mode} used without its neighbours");
    match mode {
        DC => dc(e),
        HORIZONTAL => core::array::from_fn(|n| e.left[n / 8]),
        VERTICAL => core::array::from_fn(|n| e.top[n % 8]),
        _ => plane(e),
    }
}

/// 8-132..8-141: each 4x4 sub-block has its own DC, preferring the nearer edge.
fn dc(e: &EdgeC) -> [u8; 64] {
    let sum = |s: &[u8]| s.iter().map(|&v| u16::from(v)).sum::<u16>();
    let mut out = [0u8; 64];
    for blk in 0..4 {
        let (xo, yo) = (4 * (blk % 2), 4 * (blk / 2));
        let (t, l) = (sum(&e.top[xo..xo + 4]), sum(&e.left[yo..yo + 4]));
        let both = ((t + l + 4) >> 3) as u8;
        let (top, left) = (((t + 2) >> 2) as u8, ((l + 2) >> 2) as u8);
        let (has_t, has_l) = (e.has_top, e.has_left);
        let v = match (xo > 0, yo > 0) {
            (false, false) | (true, true) if has_t && has_l => both,
            (false, false) | (true, true) if has_l => left,
            (false, false) | (true, true) if has_t => top,
            (true, false) if has_t => top,
            (true, false) if has_l => left,
            (false, true) if has_l => left,
            (false, true) if has_t => top,
            _ => 128,
        };
        for y in yo..yo + 4 {
            out[8 * y + xo..8 * y + xo + 4].fill(v);
        }
    }
    out
}

/// 8-144..8-149 with xCF = yCF = 0.
fn plane(e: &EdgeC) -> [u8; 64] {
    let top = |x: i32| i32::from(if x < 0 { e.corner } else { e.top[x as usize] });
    let left = |y: i32| i32::from(if y < 0 { e.corner } else { e.left[y as usize] });
    let h: i32 = (0..4).map(|k| (k + 1) * (top(4 + k) - top(2 - k))).sum();
    let v: i32 = (0..4).map(|k| (k + 1) * (left(4 + k) - left(2 - k))).sum();
    let a = 16 * (left(7) + top(7));
    let (b, c) = ((34 * h + 32) >> 6, (34 * v + 32) >> 6);
    core::array::from_fn(|n| plane_sample(a, b, c, (n % 8) as i32 - 3, (n / 8) as i32 - 3))
}
