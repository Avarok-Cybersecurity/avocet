//! What every form of the 2x2 box average (`HalveFn`) shares, `avocet-core`'s portable and
//! simd128 ones included: the row loop, which cuts each output row and its two source rows to
//! their extent (the only bounds the vector code then relies on), and the scalar outputs. It
//! is here, in safe code, because `avocet-core` depends on this crate and not the reverse.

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

/// Outputs `from..` of a row in plain integer arithmetic: `(a + b + c + d + 2) >> 2`.
#[inline(always)]
pub fn tail(out: &mut [u8], r0: &[u8], r1: &[u8], from: usize) {
    let (p0, p1) = (r0[2 * from..].as_chunks::<2>().0, r1[2 * from..].as_chunks::<2>().0);
    for ((o, a), b) in out[from..].iter_mut().zip(p0).zip(p1) {
        let s = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
        *o = ((s + 2) >> 2) as u8;
    }
}
