//! Luma sample interpolation (8.4.2.2.1). The half-sample values b, h and j are computed once
//! per reference picture for every integer position of the padded picture, j from the vertical
//! sums (8-247, the same integers as 8-246 gives from the horizontal ones); a quarter-sample
//! prediction is then a copy of one plane or the rounded average of two (Table 8-12).

use super::{Area, Mv};
use crate::frame::picture::{CHROMA_PAD, LUMA_PAD};
use crate::frame::{PaddedPlane, Picture, RefPicture};
use crate::kernels::Kernels;
use crate::kernels::mc::tap6;
use alloc::vec::Vec;
use core::ops::Range;

/// Rows r-2..=r+3 of a plane with `rows` rows, clamped (the border replicates the edges); or
/// the same of columns.
fn six_rows(r: usize, rows: usize) -> [usize; 6] {
    core::array::from_fn(|k| (r + k).saturating_sub(2).min(rows - 1))
}

/// Writes b, h and j for every position of `luma` into `h`, `v` and `c` (same geometry), with
/// the intermediate row in `scratch` (kept by the caller from picture to picture; any
/// contents).
pub fn half_planes(
    luma: &PaddedPlane,
    (h, v, c): (&mut PaddedPlane, &mut PaddedPlane, &mut PaddedPlane),
    scratch: &mut Vec<i16>,
    k: &Kernels,
) {
    let rows = luma.data().len() / luma.stride();
    half_planes_band_with(luma, 0..rows, (h.data_mut(), v.data_mut(), c.data_mut()), scratch, k);
}

/// `half_planes` for the padded rows `band` only: `h`, `v` and `c` are those rows of the
/// three planes. Every row is computed from the full samples alone, so any split of the rows
/// gives the same planes. `mid` keeps one row's intermediate values (any contents; resized).
pub fn half_planes_band_with(
    luma: &PaddedPlane,
    band: Range<usize>,
    (h, v, c): (&mut [u8], &mut [u8], &mut [u8]),
    mid: &mut Vec<i16>,
    k: &Kernels,
) {
    let s = luma.stride();
    let rows = luma.data().len() / s;
    assert!(band.end <= rows, "band {band:?} outside {rows} rows");
    for out in [&*h, &*v, &*c] {
        assert_eq!(out.len(), band.len() * s, "a band's rows of each plane");
    }
    mid.resize(s, 0);
    let outs = h
        .chunks_exact_mut(s)
        .zip(v.chunks_exact_mut(s))
        .zip(c.chunks_exact_mut(s));
    for (r, ((h, v), c)) in band.zip(outs) {
        let six = six_rows(r, rows).map(|r| &luma.data()[r * s..(r + 1) * s]);
        k.half_row(h, v, c, mid, six);
        // Beside the kernel's columns some taps lie outside the row: they read its end.
        for x in (0..2).chain(s - 3..s) {
            let at = six_rows(x, s);
            h[x] = ((tap6(at.map(|x| i32::from(six[2][x]))) + 16) >> 5).clamp(0, 255) as u8;
            c[x] = ((tap6(at.map(|x| i32::from(mid[x]))) + 512) >> 10).clamp(0, 255) as u8;
        }
    }
}

impl RefPicture {
    /// A reference picture made from the deblocked `pic`, by the portable kernels.
    pub fn new(pic: &Picture, frame_num: u32, id: u32) -> RefPicture {
        let mut r = RefPicture::blank(pic.y.width(), pic.y.height());
        r.refill_samples(pic, frame_num, id);
        half_planes(
            &r.luma,
            (&mut r.half_h, &mut r.half_v, &mut r.half_c),
            &mut Vec::new(),
            &Kernels::portable(),
        );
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
#[inline]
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
#[inline]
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

/// The samples `predict_luma` would give, with their row stride: where they lie in the
/// reference if they are one plane's, else averaged into `buf` (cleared at its first use only).
pub fn luma_samples<'a>(
    r: &'a RefPicture,
    area: Area,
    mv: Mv,
    buf: &'a mut Option<[u8; 256]>,
    k: &Kernels,
) -> (&'a [u8], usize) {
    match luma_source(r, area, mv) {
        (xi, yi, (tap, None)) => (tap_rows(r, xi, yi, tap), r.luma.stride()),
        _ => {
            let buf = buf.get_or_insert([0; 256]);
            predict_luma(r, area, mv, buf, 16, k);
            (&buf[..], 16)
        }
    }
}

/// Rows of `W` samples as fixed-size copies (vector moves, not `memcpy` calls).
pub(super) fn copy_rows<const W: usize>(src: &[u8], s: usize, out: &mut [u8], out_stride: usize, h: usize) {
    for y in 0..h {
        let row: &[u8; W] = src[y * s..y * s + W].try_into().expect("W samples");
        out[y * out_stride..y * out_stride + W].copy_from_slice(row);
    }
}
