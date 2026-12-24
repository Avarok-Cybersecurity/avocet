//! Motion compensation: the rounded average of two blocks (`vrhadd`, exactly
//! (a + b + 1) >> 1) and chroma interpolation (four widening multiply-accumulates, then a
//! rounding narrowing shift by 6, exactly (v + 32) >> 6; v <= 64 x 255 fits u16).

use super::load::{Block, BlockMut};
use core::arch::aarch64::*;

#[target_feature(enable = "neon")]
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
fn avg2_body(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) {
    let (a, b) = (Block::new(a, sa, w, h), Block::new(b, sb, w, h));
    let mut d = BlockMut::new(dst, ds, w, h);
    match w {
        16 => (0..h).for_each(|r| d.put_q(r, vrhaddq_u8(a.q(r), b.q(r)))),
        8 => (0..h).for_each(|r| d.put_d(r, vrhadd_u8(a.d(r), b.d(r)))),
        4 => (0..h).for_each(|r| d.put_s(r, vrhadd_u8(a.s(r), b.s(r)))),
        _ => panic!("average block width {w}"),
    }
}

#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn avg2(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { avg2_body(dst, ds, a, sa, b, sb, w, h) }
}

#[target_feature(enable = "neon")]
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
fn chroma_body(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8) {
    assert!(xf < 8 && yf < 8, "chroma fractions {xf} {yf}");
    let s = Block::new(src, ss, w + 1, h + 1);
    // Each row is read from two offsets (x and x + 1): the second as its own block one
    // byte in, so that neither reads past the row's w + 1 samples.
    let s1 = Block::new(&src[1..], ss, w, h + 1);
    let mut d = BlockMut::new(dst, ds, w, h);
    let wa = vdup_n_u8((8 - xf) * (8 - yf));
    let wb = vdup_n_u8(xf * (8 - yf));
    let wc = vdup_n_u8((8 - xf) * yf);
    let wd = vdup_n_u8(xf * yf);
    let mix = |t0, t1, b0, b1| {
        let v = vmlal_u8(vmlal_u8(vmlal_u8(vmull_u8(t0, wa), t1, wb), b0, wc), b1, wd);
        vrshrn_n_u16::<6>(v)
    };
    match w {
        8 => (0..h).for_each(|r| d.put_d(r, mix(s.d(r), s1.d(r), s.d(r + 1), s1.d(r + 1)))),
        4 => (0..h).for_each(|r| d.put_s(r, mix(s.s(r), s1.s(r), s.s(r + 1), s1.s(r + 1)))),
        _ => panic!("chroma block width {w}"),
    }
}

#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn chroma_mc(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8) {
    // SAFETY: as `avg2`.
    unsafe { chroma_body(dst, ds, src, ss, w, h, xf, yf) }
}
