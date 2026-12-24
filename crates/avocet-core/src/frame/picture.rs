//! Reference pictures: the deblocked picture with a replicated border, plus the three
//! half-sample luma planes of 8.4.2.2.1 (b, h and j for every integer position), computed
//! once when the picture becomes a reference (chapter 3, M2).
//!
//! A border of replicated samples makes reads outside the picture equal to the clamped reads
//! of Equations 8-239/8-240 and 8-262..8-269. Blocks that would reach past the border are
//! moved back onto it along that axis (`clamp_block`): beyond the border every sample the
//! block reads is the same edge sample, so the prediction does not change.

use super::plane::Plane;
use crate::inter::BlockMotion;
use alloc::vec;
use alloc::vec::Vec;

/// Luma border: at least the 16-sample block width plus the 6-tap reach (3) and the quarter
/// average's extra column (1).
pub const LUMA_PAD: usize = 32;
/// Chroma border: at least the 8-sample block width plus the bilinear filter's extra sample.
pub const CHROMA_PAD: usize = 16;

/// A plane with `pad` replicated samples on every side. Coordinates may be negative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaddedPlane {
    width: usize,
    height: usize,
    pad: usize,
    stride: usize,
    data: Vec<u8>,
}

impl PaddedPlane {
    pub fn new(width: usize, height: usize, pad: usize) -> PaddedPlane {
        let stride = width + 2 * pad;
        PaddedPlane {
            width,
            height,
            pad,
            stride,
            data: vec![0; stride * (height + 2 * pad)],
        }
    }

    /// `src` with its edge samples replicated into the border.
    pub fn from_plane(src: &Plane, pad: usize) -> PaddedPlane {
        let mut p = PaddedPlane::new(src.width(), src.height(), pad);
        p.fill_from(src);
        p
    }

    /// Overwrites the samples (same size) and the border from `src`.
    pub fn fill_from(&mut self, src: &Plane) {
        self.fill_rows(src, 0..self.height);
    }

    /// `fill_from` for the picture rows `rows` of `src` only, with their left and right border;
    /// the top border with row 0 and the bottom border with the last row (design 20: a
    /// reference picture is filled as its rows become final).
    pub fn fill_rows(&mut self, src: &Plane, rows: core::ops::Range<usize>) {
        assert_eq!((src.width(), src.height()), (self.width, self.height), "plane size");
        assert!(rows.end <= self.height, "rows {rows:?} outside {}", self.height);
        let (w, pad, stride) = (self.width, self.pad, self.stride);
        for y in rows.clone() {
            let line = src.row(y);
            let row = &mut self.data[(y + pad) * stride..(y + pad + 1) * stride];
            row[..pad].fill(line[0]);
            row[pad..pad + w].copy_from_slice(line);
            row[pad + w..].fill(line[w - 1]);
        }
        let first = (pad * stride, (pad + 1) * stride);
        let last = ((pad + self.height - 1) * stride, (pad + self.height) * stride);
        for y in 0..pad {
            if rows.start == 0 && !rows.is_empty() {
                self.data.copy_within(first.0..first.1, y * stride);
            }
            if rows.end == self.height && !rows.is_empty() {
                self.data.copy_within(last.0..last.1, (pad + self.height + y) * stride);
            }
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn pad(&self) -> usize {
        self.pad
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Offset of sample (x, y) in `data`; (x, y) must lie inside the border.
    pub fn offset(&self, x: isize, y: isize) -> usize {
        let p = self.pad as isize;
        assert!(
            (-p..self.width as isize + p).contains(&x) && (-p..self.height as isize + p).contains(&y),
            "({x}, {y}) outside the padded plane"
        );
        (y + p) as usize * self.stride + (x + p) as usize
    }

    pub fn at(&self, x: isize, y: isize) -> u8 {
        self.data[self.offset(x, y)]
    }

    /// The top-left position of an `n`-sample-wide extent at `x` (that also reads one sample
    /// further) moved onto the border: in `[-pad, width + pad - n - 1]`.
    pub fn clamp_block(&self, x: isize, n: usize, vertical: bool) -> isize {
        let (len, p) = (if vertical { self.height } else { self.width }, self.pad as isize);
        x.clamp(-p, (len + self.pad) as isize - n as isize - 1)
    }
}

/// A decoded reference picture with its half-sample planes.
#[derive(Clone, Debug)]
pub struct RefPicture {
    /// Full-sample luma G, and the half-sample planes: `half_h[x, y]` is b at (x + 1/2, y),
    /// `half_v[x, y]` is h at (x, y + 1/2), `half_c[x, y]` is j at (x + 1/2, y + 1/2).
    pub luma: PaddedPlane,
    pub half_h: PaddedPlane,
    pub half_v: PaddedPlane,
    pub half_c: PaddedPlane,
    pub cb: PaddedPlane,
    pub cr: PaddedPlane,
    /// FrameNum of the picture (its frame_num).
    pub frame_num: u32,
    /// Encoder-wide identity, used to compare reference pictures (8.7.2.1, NOTE 1).
    pub id: u32,
    /// PicOrderCnt (pic_order_cnt_type 0 streams; 0 otherwise, where nothing reads it).
    pub poc: i32,
    /// Per macroblock, the motion of its four corner 4x4 blocks (luma4x4BlkIdx 0, 5, 10,
    /// 15): what spatial direct prediction reads of a co-located picture with
    /// direct_8x8_inference_flag 1 (8.4.1.2.1). Empty unless B pictures follow.
    pub col: Vec<[BlockMotion; 4]>,
}
