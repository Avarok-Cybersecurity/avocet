//! Chroma sample interpolation (8.4.2.2.2) for 4:2:0 frames: the chroma vector equals the
//! luma vector (8-221, 8-222) in eighth chroma samples, and each sample is the bilinear
//! weighting of its four integer neighbours (8-270), the `chroma_mc` kernel; at a whole-sample
//! position that weighting is the top-left neighbour itself, a copy.

use super::interp::copy_rows;
use super::{Area, Mv};
use crate::frame::PaddedPlane;
use crate::kernels::{Kernels, mc};

/// The whole-sample position chroma block `a` moved by `mv` reads from (the samples from there
/// on), and the eighth-sample fractions.
fn source(p: &PaddedPlane, a: Area, mv: Mv) -> (&[u8], u8, u8) {
    let xi = p.clamp_block(a.x + isize::from(mv.x >> 3), a.w, false);
    let yi = p.clamp_block(a.y + isize::from(mv.y >> 3), a.h, true);
    (&p.data()[p.offset(xi, yi)..], (mv.x & 7) as u8, (mv.y & 7) as u8)
}

/// The samples `predict_chroma` would give, with their row stride: where they lie in the
/// reference at a whole-sample position, else interpolated into `buf`.
pub fn chroma_samples<'a>(
    p: &'a PaddedPlane,
    a: Area,
    mv: Mv,
    buf: &'a mut Option<[u8; 64]>,
    k: &Kernels,
) -> (&'a [u8], usize) {
    match source(p, a, mv) {
        (src, 0, 0) => (src, p.stride()),
        _ => {
            let buf = buf.get_or_insert([0; 64]);
            predict_chroma(p, a, mv, buf, 8, k);
            (&buf[..], 8)
        }
    }
}

/// predPartL0C for chroma block `a` with luma vector `mv`, written to `out` with row stride
/// `out_stride`.
pub fn predict_chroma(p: &PaddedPlane, a: Area, mv: Mv, out: &mut [u8], out_stride: usize, k: &Kernels) {
    let (src, xf, yf) = source(p, a, mv);
    match (a.w, xf | yf) {
        (8, 0) => copy_rows::<8>(src, p.stride(), out, out_stride, a.h),
        (4, 0) => copy_rows::<4>(src, p.stride(), out, out_stride, a.h),
        (2, 0) => copy_rows::<2>(src, p.stride(), out, out_stride, a.h),
        (8 | 4, _) => k.chroma_mc(out, out_stride, src, p.stride(), a.w, a.h, xf, yf),
        (2, _) => mc::chroma_mc(out, out_stride, src, p.stride(), 2, a.h, xf, yf),
        (w, _) => panic!("chroma partition width {w}"),
    }
}
