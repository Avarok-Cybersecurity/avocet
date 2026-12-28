//! The 2x2 box average behind the lookahead's half-resolution picture
//! (`ratecontrol::lowres`): the portable form of the `halve` slot, and the reference its SIMD
//! versions are tested against.

use super::Kernels;
use alloc::vec;
use alloc::vec::Vec;
use avocet_simd::HALVE_MIN_WIDTH;

/// `avocet_simd::HalveFn`: output (x, y) is `(a + b + c + d + 2) >> 2` of the samples at
/// columns 2x and 2x + 1 of rows 2y and 2y + 1. Rows are independent, so one call of `h`
/// rows gives what `h` calls of one row give.
pub fn halve(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    return super::simd128::halve(dst, ds, src, ss, w, h);
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    halve_portable(dst, ds, src, ss, w, h)
}

/// `halve` in plain Rust: every target but wasm32 with simd128, and the reference for it.
pub fn halve_portable(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize) {
    rows(dst, ds, src, ss, w, h, |out, r0, r1| row_from(out, r0, r1, 0));
}

/// Calls `row(out, r0, r1)` for each of the `h` output rows: `out` its `w` samples, `r0` and
/// `r1` the 2w samples of source rows 2y and 2y + 1.
#[inline(always)]
pub fn rows(
    dst: &mut [u8],
    ds: usize,
    src: &[u8],
    ss: usize,
    w: usize,
    h: usize,
    mut row: impl FnMut(&mut [u8], &[u8], &[u8]),
) {
    for y in 0..h {
        let out = &mut dst[y * ds..][..w];
        let (r0, r1) = (&src[2 * y * ss..][..2 * w], &src[(2 * y + 1) * ss..][..2 * w]);
        row(out, r0, r1);
    }
}

/// Outputs `from..` of one row of `rows`.
#[inline(always)]
pub fn row_from(out: &mut [u8], r0: &[u8], r1: &[u8], from: usize) {
    let (p0, p1) = (r0[2 * from..].as_chunks::<2>().0, r1[2 * from..].as_chunks::<2>().0);
    for ((o, a), b) in out[from..].iter_mut().zip(p0).zip(p1) {
        let s = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
        *o = ((s + 2) >> 2) as u8;
    }
}

/// `w`x`h` samples, each the rounded average of a 2x2 block of `px` (the `halve` kernel, whose
/// native forms take rows of `HALVE_MIN_WIDTH` outputs or more).
pub fn half_size(px: &[u8], stride: usize, (w, h): (usize, usize), k: &Kernels) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    if w >= HALVE_MIN_WIDTH {
        k.halve(&mut out, w, px, stride, w, h);
    } else {
        halve(&mut out, w, px, stride, w, h);
    }
    out
}
