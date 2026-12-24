//! Transform bypass (lossless): the coded levels are the residual itself (8-319, 8-323,
//! 8-334, 8-355), except that for horizontal and vertical intra prediction the decoder sums
//! them along the prediction direction (8.5.15). The encoder codes the differences along that
//! direction, which the decoder's sums restore exactly.

/// The largest coefficient magnitude a High-family stream may carry at 8-bit depth: c_ij and
/// d_ij lie in -2^(7 + bitDepth)..2^(7 + bitDepth) - 1 (8.5.12.1, 8.5.13.1).
pub const COEFF_MAX: i32 = (1 << 15) - 1;

/// The encoder's side of 8.5.15 on an `n` x `n` row-major block: each sample minus its
/// predecessor along the row (`horizontal`, horPredFlag 1) or the column.
pub fn difference(r: &mut [i32], n: usize, horizontal: bool) {
    debug_assert_eq!(r.len(), n * n);
    if horizontal {
        for row in r.chunks_exact_mut(n) {
            for j in (1..n).rev() {
                row[j] -= row[j - 1];
            }
        }
    } else {
        for i in (1..n).rev() {
            let (above, cur) = r.split_at_mut(i * n);
            for (c, a) in cur[..n].iter_mut().zip(&above[(i - 1) * n..]) {
                *c -= *a;
            }
        }
    }
}

/// The decoder's 8.5.15 (8-411..8-413): running sums along the row or the column.
pub fn accumulate(r: &mut [i32], n: usize, horizontal: bool) {
    debug_assert_eq!(r.len(), n * n);
    if horizontal {
        for row in r.chunks_exact_mut(n) {
            for j in 1..n {
                row[j] += row[j - 1];
            }
        }
    } else {
        for i in 1..n {
            let (above, cur) = r.split_at_mut(i * n);
            for (c, a) in cur[..n].iter_mut().zip(&above[(i - 1) * n..]) {
                *c += *a;
            }
        }
    }
}
