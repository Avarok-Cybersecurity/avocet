//! The source picture and plane errors. The source picture is padded to whole macroblocks by
//! repeating the last column and row, so padded macroblocks code cheaply; the padding lies
//! outside the crop window and is never displayed.

use super::csp::Layout;
use super::summary::SourceSummary;
use crate::frame::{Picture, Plane};
use crate::kernels::Kernels;
use crate::params::Geometry;
use core::fmt;

/// One caller plane: `stride` bytes per row.
#[derive(Clone, Copy, Debug)]
pub struct PlaneRef<'a> {
    pub stride: usize,
    pub data: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// The layout has `expected` planes; the caller passed `got`.
    PlaneCount { expected: usize, got: usize },
    /// Plane `plane` (in the layout's order) has a stride below its row size `width`.
    StrideTooSmall { plane: usize, stride: usize, width: usize },
    /// Plane `plane` is shorter than `stride * (rows - 1) + width`.
    PlaneTooShort { plane: usize, len: usize, needed: usize },
    /// A layout the encoder does not take (decision D8).
    Unsupported(Layout),
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InputError::PlaneCount { expected, got } => write!(f, "{got} planes given, the layout has {expected}"),
            InputError::StrideTooSmall { plane, stride, width } => {
                write!(f, "plane {plane}: stride {stride} is below the width {width}")
            }
            InputError::PlaneTooShort { plane, len, needed } => {
                write!(f, "plane {plane}: {len} bytes, at least {needed} needed")
            }
            InputError::Unsupported(layout) => write!(f, "input layout {layout:?} is not supported"),
        }
    }
}

/// A source picture, padded to whole macroblocks, with its sums.
#[derive(Clone, Debug)]
pub struct SourceFrame {
    pic: Picture,
    summary: SourceSummary,
}

impl SourceFrame {
    /// I420 planes (Y, Cb, Cr) of any stride, with the portable kernels.
    pub fn from_i420(geo: &Geometry, planes: [PlaneRef<'_>; 3]) -> Result<SourceFrame, InputError> {
        SourceFrame::convert(geo, Layout::I420, false, &planes)
    }

    /// A picture already padded to whole macroblocks; `kernels` take its sums.
    pub fn from_picture(pic: Picture, kernels: &Kernels) -> SourceFrame {
        let summary = SourceSummary::of(&pic, kernels);
        SourceFrame { pic, summary }
    }

    pub fn picture(&self) -> &Picture {
        &self.pic
    }

    pub fn summary(&self) -> &SourceSummary {
        &self.summary
    }

    /// The storage back, for `SourceFrame::convert_into`.
    pub fn into_picture(self) -> Picture {
        self.pic
    }
}

/// Copies the visible `w` x `h` rows (`line(y)` gives row `y`, exactly `w` bytes) into
/// `dst`, then pads.
pub(crate) fn copy_padded<'a>(dst: &mut Plane, w: usize, h: usize, line: impl Fn(usize) -> &'a [u8]) {
    for y in 0..h {
        dst.row_mut(y)[..w].copy_from_slice(line(y));
    }
    pad_row(dst, w, h);
}

/// Repeats the last visible column to the right and the last visible row downwards.
pub(crate) fn pad_row(dst: &mut Plane, w: usize, h: usize) {
    for y in 0..h {
        let row = dst.row_mut(y);
        let last = row[w - 1];
        row[w..].fill(last);
    }
    for y in h..dst.height() {
        let (above, below) = (dst.row(h - 1).to_vec(), y);
        dst.row_mut(below).copy_from_slice(&above);
    }
}
