//! Sums of absolute 4x4 Hadamard-transformed differences (halved), the distortion measure of
//! sub-sample refinement and mode decision.
//!
//! Each strip of four rows is transformed horizontally first, per 4x4 block, by two
//! butterfly stages written as fixed lane permutations (k ^ 1, then k ^ 2) so that LLVM keeps
//! whole rows in vector registers; the vertical stage is then lane by lane. For the last
//! butterflies |a + c| + |a - c| = 2 max(|a|, |c|), which halves that stage and absorbs the
//! final halving.

/// One stage of the 4-point Hadamard on every group of four lanes: lanes with bit `bit`
/// clear take `x[k] + x[k ^ bit]`, the others `x[k ^ bit] - x[k]`.
#[inline(always)]
fn butterfly<const W: usize>(x: &[i16; W], bit: usize) -> [i16; W] {
    core::array::from_fn(|k| {
        if k & bit == 0 {
            x[k] + x[k ^ bit]
        } else {
            x[k ^ bit] - x[k]
        }
    })
}

/// The horizontal transform of one row of differences.
#[inline(always)]
fn row<const W: usize>(a: &[u8; W], b: &[u8; W]) -> [i16; W] {
    let d: [i16; W] = core::array::from_fn(|k| i16::from(a[k]) - i16::from(b[k]));
    butterfly(&butterfly(&d, 1), 2)
}

/// SATD of a `W`-wide strip of four rows.
#[inline(always)]
fn strip<const W: usize>(a: [&[u8; W]; 4], b: [&[u8; W]; 4]) -> u32 {
    let (e0, e1, e2, e3) = (row(a[0], b[0]), row(a[1], b[1]), row(a[2], b[2]), row(a[3], b[3]));
    let mut sum = [0u16; W];
    for k in 0..W {
        let (s01, t01, s23, t23) = (e0[k] + e1[k], e0[k] - e1[k], e2[k] + e3[k], e2[k] - e3[k]);
        sum[k] = s01.unsigned_abs().max(s23.unsigned_abs()) + t01.unsigned_abs().max(t23.unsigned_abs());
    }
    sum.iter().map(|&s| u32::from(s)).sum()
}

/// Rows y..y + 4 of a block with row stride `s`.
#[inline(always)]
fn rows<const W: usize>(p: &[u8], s: usize, y: usize) -> [&[u8; W]; 4] {
    core::array::from_fn(|r| p[(y + r) * s..(y + r) * s + W].try_into().expect("row of W samples"))
}

/// SATD of a `W`-wide block of `h` rows.
#[inline(always)]
fn block<const W: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    (0..h)
        .step_by(4)
        .map(|y| strip::<W>(rows(a, sa, y), rows(b, sb, y)))
        .sum()
}

/// SATD of a `W`-wide strip, vertical stage first (lane-wise over the four rows), then the
/// horizontal stage on the columns gathered by their position `j` in each 4x4 block (`Q` =
/// `W` / 4 lanes). The same sum as `strip`; this order is the one simd128 keeps in vectors.
#[inline(always)]
fn strip_vertical_first<const W: usize, const Q: usize>(a: [&[u8; W]; 4], b: [&[u8; W]; 4]) -> u32 {
    let d: [[i16; W]; 4] = core::array::from_fn(|r| core::array::from_fn(|k| i16::from(a[r][k]) - i16::from(b[r][k])));
    let mut v = [[0i16; W]; 4];
    for k in 0..W {
        let (s01, t01, s23, t23) = (
            d[0][k] + d[1][k],
            d[0][k] - d[1][k],
            d[2][k] + d[3][k],
            d[2][k] - d[3][k],
        );
        (v[0][k], v[1][k], v[2][k], v[3][k]) = (s01 + s23, s01 - s23, t01 + t23, t01 - t23);
    }
    let mut sum = [0u16; Q];
    for row in &v {
        let c: [[i16; Q]; 4] = core::array::from_fn(|j| core::array::from_fn(|g| row[4 * g + j]));
        for g in 0..Q {
            let (s01, t01, s23, t23) = (
                c[0][g] + c[1][g],
                c[0][g] - c[1][g],
                c[2][g] + c[3][g],
                c[2][g] - c[3][g],
            );
            sum[g] += s01.unsigned_abs().max(s23.unsigned_abs()) + t01.unsigned_abs().max(t23.unsigned_abs());
        }
    }
    sum.iter().map(|&s| u32::from(s)).sum()
}

fn block_vertical_first<const W: usize, const Q: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    (0..h)
        .step_by(4)
        .map(|y| strip_vertical_first::<W, Q>(rows(a, sa, y), rows(b, sb, y)))
        .sum()
}

/// An 8-wide block eight rows at a time as one 16-wide strip: rows y..y + 4 on the left,
/// rows y + 4..y + 8 on the right (the 4x4 blocks are independent, so the sum is the same).
fn block8_paired(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let pair = |p: &[u8], s: usize, y: usize| -> [[u8; 16]; 4] {
        core::array::from_fn(|r| {
            let (top, low) = ((y + r) * s, (y + 4 + r) * s);
            let mut row = [0u8; 16];
            row[..8].copy_from_slice(&p[top..top + 8]);
            row[8..].copy_from_slice(&p[low..low + 8]);
            row
        })
    };
    (0..h)
        .step_by(8)
        .map(|y| {
            let (pa, pb) = (pair(a, sa, y), pair(b, sb, y));
            strip_vertical_first::<16, 4>(pa.each_ref(), pb.each_ref())
        })
        .sum()
}

/// `satd` with the vertical stage first. The wasm32 build uses it for 16-wide blocks, where
/// it is about three times as fast as `strip`'s order; on NEON it is about half as fast.
pub fn satd_vertical_first(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    match w {
        16 => block_vertical_first::<16, 4>(a, sa, b, sb, h),
        8 if h.is_multiple_of(8) => block8_paired(a, sa, b, sb, h),
        8 => block_vertical_first::<8, 2>(a, sa, b, sb, h),
        4 => block_vertical_first::<4, 1>(a, sa, b, sb, h),
        _ => panic!("SATD block width {w}"),
    }
}

/// SATD of a `w` x `h` block (`w` 16, 8 or 4; `h` a multiple of 4): `a` with stride `sa`
/// against `b` with stride `sb`.
pub fn satd(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    if w != 4 && h <= 16 {
        return super::simd128::satd(a, sa, b, sb, w, h);
    }
    satd_portable(a, sa, b, sb, w, h)
}

/// `satd` in plain Rust: every target but wasm32 with simd128 (the scalar wasm build keeps the
/// vertical-first order), and the reference for it.
pub fn satd_portable(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    match w {
        16 if cfg!(target_arch = "wasm32") => block_vertical_first::<16, 4>(a, sa, b, sb, h),
        8 if cfg!(target_arch = "wasm32") && h.is_multiple_of(8) => block8_paired(a, sa, b, sb, h),
        16 => block::<16>(a, sa, b, sb, h),
        8 => block::<8>(a, sa, b, sb, h),
        4 => block::<4>(a, sa, b, sb, h),
        _ => panic!("SATD block width {w}"),
    }
}
