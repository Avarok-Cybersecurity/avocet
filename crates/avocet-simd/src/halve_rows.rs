//! The row loop of the native `HalveFn` kernels: it cuts each output row and its two source
//! rows to their extent, the only bounds the vector code then relies on. The portable kernel
//! in `avocet-core` (`kernels::halve`) has its own loop, which this one cannot call: that
//! crate depends on this one. The arithmetic is only in the vector code and in that kernel.

use crate::HALVE_MIN_WIDTH;

/// Calls `row(out, r0, r1)` for each of the `h` output rows: `out` its `w` samples, `r0` and
/// `r1` the 2w samples of source rows 2y and 2y + 1. Panics where `w` is below
/// `HALVE_MIN_WIDTH`, which no native kernel takes.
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
    assert!(
        w >= HALVE_MIN_WIDTH,
        "halve width {w}: the native kernels take {HALVE_MIN_WIDTH} or more"
    );
    for y in 0..h {
        let out = &mut dst[y * ds..][..w];
        let (r0, r1) = (&src[2 * y * ss..][..2 * w], &src[(2 * y + 1) * ss..][..2 * w]);
        row(out, r0, r1);
    }
}
