//! Pictures shared by the input-conversion tests.

use avocet_core::input::{Layout, PlaneRef, SourceFrame};
use avocet_core::params::Geometry;

pub const W: usize = 6;
pub const H: usize = 4;

/// A deterministic I420 picture and the same samples in the other 4:2:0 layouts.
pub fn yuv() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let y = (0..W * H).map(|i| (i * 37 % 251) as u8).collect();
    let u = (0..W * H / 4).map(|i| (60 + i * 11) as u8).collect();
    let v = (0..W * H / 4).map(|i| (200 - i * 13) as u8).collect();
    (y, u, v)
}

pub fn geo() -> Geometry {
    Geometry::new(W as u32, H as u32).expect("even size")
}

pub fn convert(layout: Layout, flip: bool, planes: &[(&[u8], usize)]) -> SourceFrame {
    let refs: Vec<PlaneRef<'_>> = planes.iter().map(|&(data, stride)| PlaneRef { stride, data }).collect();
    SourceFrame::convert(&geo(), layout, flip, &refs).expect("valid planes")
}

pub fn interleave(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).flat_map(|(&x, &y)| [x, y]).collect()
}
