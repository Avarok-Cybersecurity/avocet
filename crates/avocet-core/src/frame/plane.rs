//! Sample planes covering whole macroblocks. A picture of W x H luma samples is stored as
//! 16 * PicWidthInMbs x 16 * PicHeightInMapUnits; the decoded output is its top-left W x H
//! (the crop window of 7.4.2.1.1).

use crate::params::Geometry;
use alloc::vec;
use alloc::vec::Vec;

/// One plane, `stride == width`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plane {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Plane {
    pub fn new(width: usize, height: usize) -> Self {
        Plane {
            width,
            height,
            data: vec![0; width * height],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    pub fn set(&mut self, x: usize, y: usize, v: u8) {
        self.data[y * self.width + x] = v;
    }

    pub fn row(&self, y: usize) -> &[u8] {
        &self.data[y * self.width..(y + 1) * self.width]
    }

    pub fn row_mut(&mut self, y: usize) -> &mut [u8] {
        &mut self.data[y * self.width..(y + 1) * self.width]
    }

    /// Copies an `n` x `n` row-major block in at (x, y).
    pub fn put_block(&mut self, x: usize, y: usize, n: usize, block: &[u8]) {
        match n {
            16 => self.put_rows::<16>(x, y, block),
            8 => self.put_rows::<8>(x, y, block),
            _ => {
                for r in 0..n {
                    self.row_mut(y + r)[x..x + n].copy_from_slice(&block[r * n..(r + 1) * n]);
                }
            }
        }
    }

    /// `put_block` for a width known at compile time: each row is one fixed-size copy (a
    /// vector store in wasm, where a variable-length copy is a call).
    fn put_rows<const N: usize>(&mut self, x: usize, y: usize, block: &[u8]) {
        assert_eq!(block.len(), N * N, "an N x N block");
        for (r, src) in block.as_chunks::<N>().0.iter().enumerate() {
            let at = (y + r) * self.width + x;
            let dst: &mut [u8; N] = (&mut self.data[at..at + N]).try_into().expect("N samples");
            *dst = *src;
        }
    }

    /// Reads an `n` x `n` row-major block at (x, y).
    pub fn get_block<const N2: usize>(&self, x: usize, y: usize, n: usize) -> [u8; N2] {
        core::array::from_fn(|i| self.at(x + i % n, y + i / n))
    }
}

/// A 4:2:0 picture: luma and two chroma planes covering whole macroblocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub y: Plane,
    pub cb: Plane,
    pub cr: Plane,
}

impl Picture {
    pub fn new(geo: &Geometry) -> Self {
        let (w, h) = (16 * geo.mb_width(), 16 * geo.mb_height());
        Picture {
            y: Plane::new(w, h),
            cb: Plane::new(w / 2, h / 2),
            cr: Plane::new(w / 2, h / 2),
        }
    }

    /// The decoded output: the crop window as contiguous I420 (Y, then Cb, then Cr).
    pub fn cropped_i420(&self, geo: &Geometry) -> Vec<u8> {
        let (w, h) = (geo.width(), geo.height());
        let mut out = Vec::with_capacity(w * h * 3 / 2);
        for y in 0..h {
            out.extend_from_slice(&self.y.row(y)[..w]);
        }
        for plane in [&self.cb, &self.cr] {
            for y in 0..h / 2 {
                out.extend_from_slice(&plane.row(y)[..w / 2]);
            }
        }
        out
    }
}
