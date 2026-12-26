//! Luma sample interpolation (8.4.2.2.1). The half-sample values b, h and j are computed once
//! per reference picture for every integer position of the padded picture; a quarter-sample
//! prediction is then a copy of one plane or the rounded average of two (Table 8-12).

use super::{Area, Mv};
use crate::frame::picture::{CHROMA_PAD, LUMA_PAD};
use crate::frame::{PaddedPlane, Picture, RefPicture};
use crate::kernels::Kernels;
use alloc::vec::Vec;
use core::ops::Range;

/// The 6-tap filter (1, -5, 20, 20, -5, 1) of 8-241 and 8-242.
#[inline(always)]
fn tap6(e: i32, f: i32, g: i32, h: i32, i: i32, j: i32) -> i32 {
    e + j - 5 * (f + i) + 20 * (g + h)
}

#[inline(always)]
fn clip1(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// Rows r-2..=r+3 of a plane with `rows` rows, clamped (the border replicates the edges).
fn six_rows(r: usize, rows: usize) -> [usize; 6] {
    core::array::from_fn(|k| (r + k).saturating_sub(2).min(rows - 1))
}

/// Padded rows `half_planes` computes at a time: the 16-bit intermediate rows it keeps are
/// this many plus the 6-tap reach (5), a few tens of kilobytes instead of a plane.
const BAND_ROWS: usize = 16;

/// Writes b, h and j for every position of `luma` into `h`, `v` and `c` (same geometry), in
/// bands of `BAND_ROWS` padded rows whose intermediate rows go to `scratch` (kept by the
/// caller from picture to picture; any contents).
pub fn half_planes(
    luma: &PaddedPlane,
    (h, v, c): (&mut PaddedPlane, &mut PaddedPlane, &mut PaddedPlane),
    scratch: &mut Vec<i16>,
) {
    let (s, rows) = (luma.stride(), luma.data().len() / luma.stride());
    let n = BAND_ROWS * s;
    let bands = h.data_mut().chunks_mut(n).zip(v.data_mut().chunks_mut(n));
    for (i, ((hb, vb), cb)) in bands.zip(c.data_mut().chunks_mut(n)).enumerate() {
        let first = i * BAND_ROWS;
        half_planes_band_with(luma, first..(first + BAND_ROWS).min(rows), (hb, vb, cb), scratch);
    }
}

/// `half_planes` for the padded rows `band` only: `h`, `v` and `c` are those rows of the
/// three planes. Bands are independent (each computes the b1 rows its 6-tap reach needs), so
/// any split of the rows gives the same planes (WP7 computes them on threads).
pub fn half_planes_band(luma: &PaddedPlane, band: Range<usize>, h: &mut [u8], v: &mut [u8], c: &mut [u8]) {
    half_planes_band_with(luma, band, (h, v, c), &mut Vec::new());
}

/// `half_planes_band` with its 16-bit intermediate rows in `b1` (any contents; resized).
pub fn half_planes_band_with(
    luma: &PaddedPlane,
    band: Range<usize>,
    (h, v, c): (&mut [u8], &mut [u8], &mut [u8]),
    b1: &mut Vec<i16>,
) {
    let s = luma.stride();
    let rows = luma.data().len() / s;
    let src = luma.data();
    assert!(band.end <= rows, "band {band:?} outside {rows} rows");
    for out in [&*h, &*v, &*c] {
        assert_eq!(out.len(), band.len() * s, "a band's rows of each plane");
    }
    // b1 (8-241) for the band's rows and the reach of the vertical taps (rows r-2..=r+3,
    // clamped); columns outside the plane read the clamped column.
    let (lo, hi) = (band.start.saturating_sub(2), (band.end + 3).min(rows));
    // Every entry of rows lo..hi is written below before it is read.
    b1.resize(s * (hi - lo), 0);
    for r in lo..hi {
        let line = &src[r * s..(r + 1) * s];
        let out = &mut b1[(r - lo) * s..(r - lo + 1) * s];
        let at = |x: isize| i32::from(line[x.clamp(0, s as isize - 1) as usize]);
        for x in (0..2).chain(s - 3..s) {
            let x = x as isize;
            out[x as usize] = tap6(at(x - 2), at(x - 1), at(x), at(x + 1), at(x + 2), at(x + 3)) as i16;
        }
        // Lane-wise over x: the six taps are six shifted views of the line.
        let n = s - 5;
        let tap = |k: usize| &line[k..k + n];
        let (t0, t1, t2, t3, t4, t5) = (tap(0), tap(1), tap(2), tap(3), tap(4), tap(5));
        for (x, o) in out[2..s - 3].iter_mut().enumerate() {
            let v = |t: &[u8]| i16::from(t[x]);
            *o = v(t0) + v(t5) - 5 * (v(t1) + v(t4)) + 20 * (v(t2) + v(t3));
        }
    }
    for r in band.clone() {
        let rr = six_rows(r, rows);
        let row = |k: usize| &src[rr[k] * s..rr[k] * s + s];
        let (r0, r1, r2, r3, r4, r5) = (row(0), row(1), row(2), row(3), row(4), row(5));
        let at = (r - band.start) * s;
        let hv = &mut v[at..at + s];
        for x in 0..s {
            let v = |r: &[u8]| i16::from(r[x]);
            let h1 = v(r0) + v(r5) - 5 * (v(r1) + v(r4)) + 20 * (v(r2) + v(r3));
            hv[x] = ((h1 + 16) >> 5).clamp(0, 255) as u8;
        }
        let brow = |k: usize| &b1[(rr[k] - lo) * s..(rr[k] - lo) * s + s];
        let (q0, q1, q2, q3, q4, q5) = (brow(0), brow(1), brow(2), brow(3), brow(4), brow(5));
        let cj = &mut c[at..at + s];
        for x in 0..s {
            let j1 = tap6(
                i32::from(q0[x]),
                i32::from(q1[x]),
                i32::from(q2[x]),
                i32::from(q3[x]),
                i32::from(q4[x]),
                i32::from(q5[x]),
            );
            cj[x] = clip1((j1 + 512) >> 10);
        }
        let bh = &mut h[at..at + s];
        for (o, &b) in bh.iter_mut().zip(&b1[(r - lo) * s..(r - lo + 1) * s]) {
            *o = clip1((i32::from(b) + 16) >> 5);
        }
    }
}

impl RefPicture {
    /// A reference picture made from the deblocked `pic`.
    pub fn new(pic: &Picture, frame_num: u32, id: u32) -> RefPicture {
        let mut r = RefPicture::blank(pic.y.width(), pic.y.height());
        r.refill_samples(pic, frame_num, id);
        half_planes(&r.luma, (&mut r.half_h, &mut r.half_v, &mut r.half_c), &mut Vec::new());
        r
    }

    /// Storage for a reference picture of `width` x `height` luma samples (whole
    /// macroblocks), all zero: what `refill_samples` and `half_planes` construct a reference in.
    pub fn blank(width: usize, height: usize) -> RefPicture {
        let luma = || PaddedPlane::new(width, height, LUMA_PAD);
        let chroma = || PaddedPlane::new(width / 2, height / 2, CHROMA_PAD);
        RefPicture {
            luma: luma(),
            half_h: luma(),
            half_v: luma(),
            half_c: luma(),
            cb: chroma(),
            cr: chroma(),
            frame_num: 0,
            id: 0,
            poc: 0,
            col: Vec::new(),
        }
    }

    /// Reuses this picture's storage for `pic` (same size): the full-sample planes. The
    /// half-sample planes are then the caller's to compute (`half_planes`, or in bands).
    pub fn refill_samples(&mut self, pic: &Picture, frame_num: u32, id: u32) {
        self.luma.fill_from(&pic.y);
        self.cb.fill_from(&pic.cb);
        self.cr.fill_from(&pic.cr);
        self.frame_num = frame_num;
        self.id = id;
    }

    /// The planes indexed as `QPEL` names them: 0 G, 1 b, 2 h, 3 j.
    pub fn luma_planes(&self) -> [&PaddedPlane; 4] {
        [&self.luma, &self.half_h, &self.half_v, &self.half_c]
    }
}

/// One plane sample a quarter-sample position reads: plane (0 G, 1 b, 2 h, 3 j) and offset.
pub type PlaneTap = (u8, u8, u8);

/// Table 8-12 as plane reads, indexed `[yFrac][xFrac]`: one tap, or two to average
/// (8-250..8-261) with rounding up.
pub const QPEL: [[(PlaneTap, Option<PlaneTap>); 4]; 4] = [
    [
        ((0, 0, 0), None),
        ((0, 0, 0), Some((1, 0, 0))),
        ((1, 0, 0), None),
        ((1, 0, 0), Some((0, 1, 0))),
    ],
    [
        ((0, 0, 0), Some((2, 0, 0))),
        ((1, 0, 0), Some((2, 0, 0))),
        ((1, 0, 0), Some((3, 0, 0))),
        ((1, 0, 0), Some((2, 1, 0))),
    ],
    [
        ((2, 0, 0), None),
        ((2, 0, 0), Some((3, 0, 0))),
        ((3, 0, 0), None),
        ((3, 0, 0), Some((2, 1, 0))),
    ],
    [
        ((2, 0, 0), Some((0, 0, 1))),
        ((2, 0, 0), Some((1, 0, 1))),
        ((3, 0, 0), Some((1, 0, 1))),
        ((2, 1, 0), Some((1, 0, 1))),
    ],
];

/// The integer position and the plane taps of luma block `a` moved by `mv`, with the
/// position moved onto the border (`PaddedPlane::clamp_block`).
pub fn luma_source(r: &RefPicture, a: Area, mv: Mv) -> (isize, isize, (PlaneTap, Option<PlaneTap>)) {
    let xi = r.luma.clamp_block(a.x + isize::from(mv.x >> 2), a.w, false);
    let yi = r.luma.clamp_block(a.y + isize::from(mv.y >> 2), a.h, true);
    (
        xi,
        yi,
        QPEL[usize::from((mv.y & 3) as u8)][usize::from((mv.x & 3) as u8)],
    )
}

/// The samples of plane tap `t` from integer position (`xi`, `yi`) on, rows `r.luma.stride()`
/// apart.
pub fn tap_rows(r: &RefPicture, xi: isize, yi: isize, t: PlaneTap) -> &[u8] {
    let p = r.luma_planes()[usize::from(t.0)];
    &p.data()[p.offset(xi + isize::from(t.1), yi + isize::from(t.2))..]
}

/// predPartL0L for luma block `area` of the current picture with vector `mv`, written to
/// `out` with row stride `out_stride`: one plane's samples, or the average of two (`avg2`).
pub fn predict_luma(r: &RefPicture, area: Area, mv: Mv, out: &mut [u8], out_stride: usize, k: &Kernels) {
    assert!(matches!(area.w, 16 | 8 | 4), "luma partition width {}", area.w);
    let (xi, yi, (a, b)) = luma_source(r, area, mv);
    let s = r.luma.stride();
    let at = |t: PlaneTap| tap_rows(r, xi, yi, t);
    let pa = at(a);
    match b {
        None => match area.w {
            16 => copy_rows::<16>(pa, s, out, out_stride, area.h),
            8 => copy_rows::<8>(pa, s, out, out_stride, area.h),
            _ => copy_rows::<4>(pa, s, out, out_stride, area.h),
        },
        Some(b) => k.avg2(out, out_stride, pa, s, at(b), s, area.w, area.h),
    }
}

/// Rows of `W` samples as fixed-size copies (vector moves, not `memcpy` calls).
pub(super) fn copy_rows<const W: usize>(src: &[u8], s: usize, out: &mut [u8], out_stride: usize, h: usize) {
    for y in 0..h {
        let row: &[u8; W] = src[y * s..y * s + W].try_into().expect("W samples");
        out[y * out_stride..y * out_stride + W].copy_from_slice(row);
    }
}
