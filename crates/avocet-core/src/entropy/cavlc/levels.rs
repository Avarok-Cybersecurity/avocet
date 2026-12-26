//! Level coding (9.2.2): the inverse of the decoder's levelCode derivation.

use crate::bitstream::BitWriter;
use crate::entropy::writer::Block;

/// The largest |level| that CAVLC can code with level_prefix <= 15, the limit of the
/// Baseline, Constrained Baseline, Main and Extended profiles (9.2.2.1, NOTE). The tightest
/// case is suffixLength 0 or 1: level_prefix 15 reaches levelCode 30 + 4095 = 4125, and
/// levelCode 2|level| - 1 <= 4125 gives |level| <= 2063.
pub const MAX_LEVEL: i32 = 2063;

/// level_prefix, level_suffix and levelSuffixSize for `level_code` (already reduced by 2 for
/// the first level after fewer than three trailing ones) at `suffix_length`.
pub fn prefix_suffix(level_code: u32, suffix_length: u32) -> (u32, u32, u32) {
    if suffix_length == 0 {
        if level_code < 14 {
            return (level_code, 0, 0);
        }
        if level_code < 30 {
            return (14, level_code - 14, 4);
        }
    } else if level_code >> suffix_length < 15 {
        return (
            level_code >> suffix_length,
            level_code & ((1 << suffix_length) - 1),
            suffix_length,
        );
    }
    // level_prefix p >= 15: levelCode = base + level_suffix + offset(p), with level_suffix
    // in 0..2^(p - 3), offset(15) = 0 and offset(p) = 2^(p - 3) - 4096 for p >= 16 (steps 4-6).
    let base = (15 << suffix_length) + if suffix_length == 0 { 15 } else { 0 };
    let rest = level_code - base;
    if rest < 1 << 12 {
        return (15, rest, 12);
    }
    let mut prefix = 16;
    loop {
        let size = prefix - 3;
        let offset = (1 << size) - 4096;
        if rest - offset < 1 << size {
            return (prefix, rest - offset, size);
        }
        prefix += 1;
    }
}

/// Writes the levels of `b` that `left` names, from its highest bit down: those of a block
/// with `total` levels after its `t1` trailing ones (9.2.2 steps 1-11).
#[inline(always)]
pub fn write(w: &mut BitWriter, b: &Block, mut left: u32, total: usize, t1: usize) {
    let mut suffix_length = u32::from(total > 10 && t1 < 3);
    let mut first = t1 < 3;
    while left != 0 {
        let k = left.ilog2();
        left ^= 1 << k;
        let level = b.level(k as usize);
        let abs = level.unsigned_abs();
        let mut code = 2 * abs - 2 + u32::from(level < 0);
        if first {
            code -= 2;
            first = false;
        }
        // level_prefix zeros, its terminating one, then level_suffix: one write when it fits.
        // The common cases (no escape) first; prefix_suffix does the rest.
        if suffix_length == 0 && code < 14 {
            w.put_fitted(code + 1, 1);
        } else if suffix_length > 0 && code >> suffix_length < 15 {
            w.put_fitted(
                (code >> suffix_length) + 1 + suffix_length,
                (1 << suffix_length) | (code & ((1 << suffix_length) - 1)),
            );
        } else {
            let (prefix, suffix, size) = prefix_suffix(code, suffix_length);
            let tail = (1 << size) | suffix;
            if prefix + 1 + size <= 32 {
                w.put_fitted(prefix + 1 + size, tail);
            } else {
                w.put_fitted(prefix, 0);
                w.put_fitted(1 + size, tail);
            }
        }
        if suffix_length == 0 {
            suffix_length = 1;
        }
        if abs > 3 << (suffix_length - 1) && suffix_length < 6 {
            suffix_length += 1;
        }
    }
}
