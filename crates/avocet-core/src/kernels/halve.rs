//! The 2x2 box average behind the lookahead's half-resolution picture
//! (`ratecontrol::lowres`): the portable form of the `halve` slot, and the reference its SIMD
//! versions are tested against. The row loop and the scalar outputs are
//! `avocet_simd::halve_rows`, which the native kernels use too; the tests hold them to the
//! definition written out (`tests/lowres_search.rs`, `halve_rounds_once`).

use avocet_simd::halve_rows::{rows, tail};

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
    rows(dst, ds, src, ss, w, h, |out, r0, r1| tail(out, r0, r1, 0));
}
