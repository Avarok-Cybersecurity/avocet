//! Caller planes of any accepted layout into a padded 4:2:0 `SourceFrame`: I420, YV12, NV12
//! and NV21 are copied (chroma reordered or de-interleaved); packed RGB is converted to
//! Y'CbCr 4:2:0, BT.709 matrix (Table E-5, matrix_coefficients 1), limited range (E.2.1:
//! Y' in 16..=235, Cb and Cr in 16..=240), each chroma sample the mean of its 2x2 block.
//! `flip` reads the caller's rows bottom-up (x264's VerticalFlip).

use super::csp::Layout;
use super::layout::{InputError, PlaneRef, SourceFrame, copy_padded, pad_row};
use crate::frame::{Picture, Plane};
use crate::kernels::Kernels;
use crate::params::Geometry;

/// Checks plane count, strides and lengths against `layout` at `width` x `height`.
pub fn check_planes(
    layout: Layout,
    width: usize,
    height: usize,
    high_depth: bool,
    planes: &[PlaneRef<'_>],
) -> Result<(), InputError> {
    let shapes = layout.planes(width, height, high_depth);
    let shapes = shapes.as_slice();
    if planes.len() != shapes.len() {
        return Err(InputError::PlaneCount {
            expected: shapes.len(),
            got: planes.len(),
        });
    }
    for (n, (p, s)) in planes.iter().zip(shapes).enumerate() {
        if p.stride < s.row_bytes {
            return Err(InputError::StrideTooSmall {
                plane: n,
                stride: p.stride,
                width: s.row_bytes,
            });
        }
        let needed = if s.rows == 0 {
            0
        } else {
            p.stride * (s.rows - 1) + s.row_bytes
        };
        if p.data.len() < needed {
            return Err(InputError::PlaneTooShort {
                plane: n,
                len: p.data.len(),
                needed,
            });
        }
    }
    Ok(())
}

/// Fixed-point BT.709 coefficients, 16 fractional bits, derived from Kr = 0.2126 and
/// Kb = 0.0722 (in units of 1/10000) and the limited-range scales 219/255 and 224/255.
const fn coef(num: i64, den: i64) -> i32 {
    ((num * 65536 * 2 + den) / (2 * den)) as i32
}
const KR: i64 = 2126;
const KB: i64 = 722;
const KG: i64 = 10000 - KR - KB;
const Y_RGB: [i32; 3] = [
    coef(219 * KR, 255 * 10000),
    coef(219 * KG, 255 * 10000),
    coef(219 * KB, 255 * 10000),
];
/// Cb = (B - Y) / (2 (1 - Kb)), Cr = (R - Y) / (2 (1 - Kr)), scaled by 224/255.
const CB_RGB: [i32; 3] = [
    -coef(224 * KR, 255 * 2 * (10000 - KB)),
    -coef(224 * KG, 255 * 2 * (10000 - KB)),
    coef(224, 255 * 2),
];
const CR_RGB: [i32; 3] = [
    coef(224, 255 * 2),
    -coef(224 * KG, 255 * 2 * (10000 - KR)),
    -coef(224 * KB, 255 * 2 * (10000 - KR)),
];

fn dot(c: &[i32; 3], rgb: [i32; 3]) -> i32 {
    c[0] * rgb[0] + c[1] * rgb[1] + c[2] * rgb[2]
}

/// (`sum` / 2^shift) + `offset`, rounded to nearest, clamped to a byte.
fn to_u8(sum: i32, shift: u32, offset: i32) -> u8 {
    let v = ((sum + (1 << (shift - 1))) >> shift) + offset;
    v.clamp(0, 255) as u8
}

impl SourceFrame {
    /// Validates and converts one caller picture of the stream's geometry, with the portable
    /// kernels.
    pub fn convert(
        geo: &Geometry,
        layout: Layout,
        flip: bool,
        planes: &[PlaneRef<'_>],
    ) -> Result<SourceFrame, InputError> {
        SourceFrame::convert_into(Picture::new(geo), geo, layout, flip, planes, &Kernels::portable())
    }

    /// `convert` into `storage`, a picture of the geometry's size with any samples (every
    /// sample is written, padding included): e.g. `CoreEncoder::source_storage`. `kernels` take
    /// the picture's sums.
    ///
    /// # Panics
    /// If `storage` is not of the geometry's size.
    pub fn convert_into(
        storage: Picture,
        geo: &Geometry,
        layout: Layout,
        flip: bool,
        planes: &[PlaneRef<'_>],
        kernels: &Kernels,
    ) -> Result<SourceFrame, InputError> {
        if !layout.encodable() {
            return Err(InputError::Unsupported(layout));
        }
        let (w, h) = (geo.width(), geo.height());
        check_planes(layout, w, h, false, planes)?;
        let mut pic = storage;
        let size = (16 * geo.mb_width(), 16 * geo.mb_height());
        assert_eq!(
            (pic.y.width(), pic.y.height()),
            size,
            "source storage of the stream's size"
        );
        let row = |p: &PlaneRef<'_>, rows: usize, y: usize| -> usize {
            let sy = if flip { rows - 1 - y } else { y };
            sy * p.stride
        };
        match layout {
            Layout::I420 | Layout::Yv12 => {
                let (u, v) = if layout == Layout::I420 { (1, 2) } else { (2, 1) };
                let dims = [(w, h), (w / 2, h / 2), (w / 2, h / 2)];
                for (dst, n) in [(&mut pic.y, 0), (&mut pic.cb, u), (&mut pic.cr, v)] {
                    let (pw, ph) = dims[n];
                    copy_padded(dst, pw, ph, |y| &planes[n].data[row(&planes[n], ph, y)..][..pw]);
                }
            }
            Layout::Nv12 | Layout::Nv21 => {
                copy_padded(&mut pic.y, w, h, |y| &planes[0].data[row(&planes[0], h, y)..][..w]);
                let first_is_cb = layout == Layout::Nv12;
                let (cw, ch) = (w / 2, h / 2);
                for (dst, take) in [
                    (&mut pic.cb, !first_is_cb as usize),
                    (&mut pic.cr, first_is_cb as usize),
                ] {
                    fill(dst, cw, ch, |y, out| {
                        let line = &planes[1].data[row(&planes[1], ch, y)..][..2 * cw];
                        for (x, o) in out.iter_mut().enumerate() {
                            *o = line[2 * x + take];
                        }
                    });
                }
            }
            _ => {
                let (bpp, off) = layout.packed_rgb().expect("every other encodable layout is packed RGB");
                let p = &planes[0];
                let px = |x: usize, y: usize| -> [i32; 3] {
                    let at = row(p, h, y) + bpp * x;
                    off.map(|o| i32::from(p.data[at + o]))
                };
                fill(&mut pic.y, w, h, |y, out| {
                    for (x, o) in out.iter_mut().enumerate() {
                        *o = to_u8(dot(&Y_RGB, px(x, y)), 16, 16);
                    }
                });
                for (dst, c) in [(&mut pic.cb, &CB_RGB), (&mut pic.cr, &CR_RGB)] {
                    fill(dst, w / 2, h / 2, |y, out| {
                        for (x, o) in out.iter_mut().enumerate() {
                            let s: i32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                                .iter()
                                .map(|(dx, dy)| dot(c, px(2 * x + dx, 2 * y + dy)))
                                .sum();
                            *o = to_u8(s, 18, 128);
                        }
                    });
                }
            }
        }
        Ok(SourceFrame::from_picture(pic, kernels))
    }
}

/// Fills the visible `w` x `h` part of `dst` row by row through `f`, then pads.
fn fill(dst: &mut Plane, w: usize, h: usize, mut f: impl FnMut(usize, &mut [u8])) {
    for y in 0..h {
        f(y, &mut dst.row_mut(y)[..w]);
    }
    pad_row(dst, w, h);
}
