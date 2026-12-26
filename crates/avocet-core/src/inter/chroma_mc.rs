//! Chroma sample interpolation (8.4.2.2.2) for 4:2:0 frames: the chroma vector equals the
//! luma vector (8-221, 8-222) in eighth chroma samples, and each sample is the bilinear
//! weighting of its four integer neighbours (8-270), the `chroma_mc` kernel; at a whole-sample
//! position that weighting is the top-left neighbour itself, a copy.

use super::interp::copy_rows;
use super::{Area, Mv};
use crate::frame::PaddedPlane;
use crate::kernels::{Kernels, mc};

/// predPartL0C for chroma block `a` with luma vector `mv`, written to `out` with row stride
/// `out_stride`.
pub fn predict_chroma(p: &PaddedPlane, a: Area, mv: Mv, out: &mut [u8], out_stride: usize, k: &Kernels) {
    let xi = p.clamp_block(a.x + isize::from(mv.x >> 3), a.w, false);
    let yi = p.clamp_block(a.y + isize::from(mv.y >> 3), a.h, true);
    let (xf, yf) = ((mv.x & 7) as u8, (mv.y & 7) as u8);
    let src = &p.data()[p.offset(xi, yi)..];
    match (a.w, xf | yf) {
        (8, 0) => copy_rows::<8>(src, p.stride(), out, out_stride, a.h),
        (4, 0) => copy_rows::<4>(src, p.stride(), out, out_stride, a.h),
        (2, 0) => copy_rows::<2>(src, p.stride(), out, out_stride, a.h),
        (8 | 4, _) => k.chroma_mc(out, out_stride, src, p.stride(), a.w, a.h, xf, yf),
        (2, _) => mc::chroma_mc(out, out_stride, src, p.stride(), 2, a.h, xf, yf),
        (w, _) => panic!("chroma partition width {w}"),
    }
}
