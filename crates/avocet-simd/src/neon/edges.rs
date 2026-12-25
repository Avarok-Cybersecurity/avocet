//! The deblocking kernels' memory side: each edge's window checked once (`BlockMut`), its
//! sample sets loaded into lanes (vertical luma edges through an 8x16 byte transpose,
//! vertical chroma edges through a 4-way deinterleaving load), filtered by `deblock` and
//! stored back.

use super::deblock::{chroma, lanes, luma};
use super::load::BlockMut;
use crate::EdgeFilter;
use core::arch::aarch64::*;

/// Byte transpose of two 8x8 blocks: lane j of row k (j < 8: block 0, else block 1) goes to
/// lane k (+ 8) of row j. Its own inverse.
#[target_feature(enable = "neon")]
#[inline]
fn transpose8(r: [uint8x16_t; 8]) -> [uint8x16_t; 8] {
    let a = vtrnq_u8(r[0], r[1]);
    let b = vtrnq_u8(r[2], r[3]);
    let c = vtrnq_u8(r[4], r[5]);
    let d = vtrnq_u8(r[6], r[7]);
    let w = vreinterpretq_u16_u8;
    let e = vtrnq_u16(w(a.0), w(b.0));
    let f = vtrnq_u16(w(a.1), w(b.1));
    let g = vtrnq_u16(w(c.0), w(d.0));
    let h = vtrnq_u16(w(c.1), w(d.1));
    let x = vreinterpretq_u32_u16;
    let i = vtrnq_u32(x(e.0), x(g.0));
    let j = vtrnq_u32(x(f.0), x(h.0));
    let k = vtrnq_u32(x(e.1), x(g.1));
    let l = vtrnq_u32(x(f.1), x(h.1));
    let y = vreinterpretq_u8_u32;
    [y(i.0), y(j.0), y(k.0), y(l.0), y(i.1), y(j.1), y(k.1), y(l.1)]
}

#[target_feature(enable = "neon")]
fn luma_h_body(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    let mut b = BlockMut::new(pix, stride, 16, 8);
    let mut v: [uint8x16_t; 8] = core::array::from_fn(|r| b.get_q(r));
    luma(&mut v, &lanes(f, false));
    for (r, row) in v.iter().enumerate().take(7).skip(1) {
        b.put_q(r, *row);
    }
}

#[target_feature(enable = "neon")]
fn luma_v_body(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    let mut b = BlockMut::new(pix, stride, 8, 16);
    let rows: [uint8x16_t; 8] = core::array::from_fn(|k| vcombine_u8(b.get_d(k), b.get_d(k + 8)));
    let mut v = transpose8(rows);
    luma(&mut v, &lanes(f, false));
    let out = transpose8(v);
    for (k, row) in out.iter().enumerate() {
        b.put_d(k, vget_low_u8(*row));
        b.put_d(k + 8, vget_high_u8(*row));
    }
}

#[target_feature(enable = "neon")]
fn chroma_h_body(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    let (mut b, mut r) = (BlockMut::new(cb, stride, 8, 4), BlockMut::new(cr, stride, 8, 4));
    let mut v: [uint8x16_t; 4] = core::array::from_fn(|k| vcombine_u8(b.get_d(k), r.get_d(k)));
    chroma(&mut v, &lanes(f, true));
    for (k, row) in v.iter().enumerate().take(3).skip(1) {
        b.put_d(k, vget_low_u8(*row));
        r.put_d(k, vget_high_u8(*row));
    }
}

#[target_feature(enable = "neon")]
fn chroma_v_body(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    let (mut b, mut r) = (BlockMut::new(cb, stride, 4, 8), BlockMut::new(cr, stride, 4, 8));
    // Rows 0-7 of Cb then of Cr, 4 samples each: deinterleaved, vector n holds sample n.
    let mut buf = [0u8; 64];
    for k in 0..8 {
        buf[4 * k..4 * k + 4].copy_from_slice(&b.get4(k));
        buf[32 + 4 * k..32 + 4 * k + 4].copy_from_slice(&r.get4(k));
    }
    // SAFETY: `buf` holds the 64 bytes vld4q_u8 reads; no alignment is needed.
    let t = unsafe { vld4q_u8(buf.as_ptr()) };
    let mut v = [t.0, t.1, t.2, t.3];
    chroma(&mut v, &lanes(f, true));
    let t = uint8x16x4_t(v[0], v[1], v[2], v[3]);
    // SAFETY: `buf` holds the 64 bytes vst4q_u8 writes; no alignment is needed.
    unsafe { vst4q_u8(buf.as_mut_ptr(), t) };
    for k in 0..8 {
        let at = |o: usize| -> [u8; 4] { buf[o..o + 4].try_into().expect("4 samples") };
        b.put4(k, at(4 * k));
        r.put4(k, at(32 + 4 * k));
    }
}

pub fn luma_h(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { luma_h_body(pix, stride, f) }
}

pub fn luma_v(pix: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { luma_v_body(pix, stride, f) }
}

pub fn chroma_h(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { chroma_h_body(cb, cr, stride, f) }
}

pub fn chroma_v(cb: &mut [u8], cr: &mut [u8], stride: usize, f: &EdgeFilter) {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { chroma_v_body(cb, cr, stride, f) }
}
