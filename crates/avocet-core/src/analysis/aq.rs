//! Adaptive quantisation (avocet's own formula for x264's aq-mode 1, COMPAT C37/C38): each
//! macroblock's QP offset is strength · (log2(1 + v) − mean), where v is the macroblock's
//! luma variance per sample and the mean is taken over the picture, so flat areas, where
//! quantisation noise shows, get a lower QP and textured areas, which mask it, a higher
//! one, while the picture's mean QP stays where rate control put it. Integer arithmetic
//! (log2 in 1/256 units) keeps the offsets identical on every target.

use crate::input::summary::LumaSums;
use crate::params::Geometry;
use alloc::vec::Vec;

/// Offsets are bounded so that the mb_qp_delta between neighbours stays in range (7.4.5).
pub const MAX_OFFSET: i32 = 12;

/// log2(x) in units of 1/256, for x ≥ 1.
pub fn log2_q8(x: u64) -> i32 {
    assert!(x >= 1, "log2 of 0");
    let int = 63 - x.leading_zeros();
    // Mantissa in [1, 2) as a 1.31 fixed-point number, then one fraction bit per squaring.
    let mut m = if int >= 31 { x >> (int - 31) } else { x << (31 - int) };
    let mut frac = 0i32;
    for bit in (0..8).rev() {
        m = (m * m) >> 31;
        if m >= 1 << 32 {
            m >>= 1;
            frac |= 1 << bit;
        }
    }
    (int as i32) << 8 | frac
}

/// 256 · Σ (x − mean)² over the macroblock's 256 luma samples, i.e. 65 536 times the
/// variance per sample, from the macroblock's sum and sum of squares.
fn energy([sum, sq]: [u32; 2]) -> u64 {
    let (sum, sq) = (u64::from(sum), u64::from(sq));
    256 * sq - sum * sum
}

/// The QP offset of every macroblock in raster order; `strength_x100` 100 is strength 1.0.
pub fn offsets(luma: &LumaSums, geo: &Geometry, strength_x100: u16) -> Vec<i8> {
    assert_eq!(luma.mbs.len(), geo.mb_count(), "the sums of the stream's macroblocks");
    let logs: Vec<i32> = (0..geo.mb_count())
        .map(|a| {
            let e = energy(luma.mbs[a]);
            log2_q8(e + 65_536) - (16 << 8) // log2(1 + variance), 1/256 units
        })
        .collect();
    let n = logs.len() as i64;
    let mean = logs.iter().map(|&l| i64::from(l)).sum::<i64>().div_euclid(n);
    let scale = i64::from(strength_x100);
    logs.iter()
        .map(|&l| {
            let q8x100 = (i64::from(l) - mean) * scale;
            let q = (q8x100 + 12_800).div_euclid(25_600); // nearest integer QP
            q.clamp(-i64::from(MAX_OFFSET), i64::from(MAX_OFFSET)) as i8
        })
        .collect()
}
