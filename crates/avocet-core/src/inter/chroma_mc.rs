//! Chroma sample interpolation (8.4.2.2.2) for 4:2:0 frames: the chroma vector equals the
//! luma vector (8-221, 8-222) in eighth chroma samples, and each sample is the bilinear
//! weighting of its four integer neighbours (8-270).

use super::{Area, Mv};
use crate::frame::PaddedPlane;

/// predPartL0C for chroma block `a` with luma vector `mv`, written to `out` with row stride
/// `out_stride`.
pub fn predict_chroma(p: &PaddedPlane, a: Area, mv: Mv, out: &mut [u8], out_stride: usize) {
    match a.w {
        8 => predict_rows::<8>(p, a, mv, out, out_stride),
        4 => predict_rows::<4>(p, a, mv, out, out_stride),
        2 => predict_rows::<2>(p, a, mv, out, out_stride),
        w => panic!("chroma partition width {w}"),
    }
}

/// `predict_chroma` for blocks `W` samples wide, with each row's taps as fixed-size arrays.
fn predict_rows<const W: usize>(p: &PaddedPlane, a: Area, mv: Mv, out: &mut [u8], out_stride: usize) {
    let xi = p.clamp_block(a.x + isize::from(mv.x >> 3), W, false);
    let yi = p.clamp_block(a.y + isize::from(mv.y >> 3), a.h, true);
    let (xf, yf) = (u16::from((mv.x & 7) as u8), u16::from((mv.y & 7) as u8));
    let wa = (8 - xf) * (8 - yf);
    let wb = xf * (8 - yf);
    let wc = (8 - xf) * yf;
    let wd = xf * yf;
    let s = p.stride();
    let data = p.data();
    let base = p.offset(xi, yi);
    let taps = |at: usize| -> ([u8; W], [u8; W]) {
        (
            data[at..at + W].try_into().expect("W samples"),
            data[at + 1..at + 1 + W].try_into().expect("W samples"),
        )
    };
    for row in 0..a.h {
        let (t0, t1) = taps(base + row * s);
        let (b0, b1) = taps(base + (row + 1) * s);
        let dst: &mut [u8; W] = (&mut out[row * out_stride..row * out_stride + W])
            .try_into()
            .expect("W samples");
        for k in 0..W {
            let v = wa * u16::from(t0[k]) + wb * u16::from(t1[k]) + wc * u16::from(b0[k]) + wd * u16::from(b1[k]);
            dst[k] = ((v + 32) >> 6) as u8;
        }
    }
}
