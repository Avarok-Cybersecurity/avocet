//! `FrameSource`: where frames come from (design 2.7). A source knows its picture format
//! and hands out whole frames as contiguous planes; a truncated last frame ends the stream.

use avocet::Colorspace;
use avocet_core::input::Layout;
use avocet_core::params::Fps;
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub width: u32,
    pub height: u32,
    /// The rate the input declares (y4m `F`); raw input declares none.
    pub fps: Option<Fps>,
    /// The y4m `A` field as written; `0:0` (or absent) means unknown.
    pub sar: (u16, u16),
    pub csp: Colorspace,
}

impl SourceInfo {
    /// The planes of one frame, in order, as (row bytes, rows); stored without padding.
    pub fn plane_shapes(&self) -> Vec<(usize, usize)> {
        layout_of(self.csp)
            .planes(self.width as usize, self.height as usize, false)
            .as_slice()
            .iter()
            .map(|p| (p.row_bytes, p.rows))
            .collect()
    }

    pub fn frame_bytes(&self) -> usize {
        self.plane_shapes().iter().map(|(w, h)| w * h).sum()
    }
}

/// The core layout of the colourspaces the CLI can read.
pub fn layout_of(csp: Colorspace) -> Layout {
    match csp {
        Colorspace::YV12 => Layout::Yv12,
        Colorspace::NV12 => Layout::Nv12,
        Colorspace::NV21 => Layout::Nv21,
        Colorspace::RGB => Layout::Rgb,
        Colorspace::BGR => Layout::Bgr,
        Colorspace::BGRA => Layout::Bgra,
        _ => Layout::I420,
    }
}

pub trait FrameSource {
    fn info(&self) -> &SourceInfo;
    /// Fills `buf` (resized to one frame) with the next frame; `false` at the end of the
    /// input, including a frame cut short.
    fn read_frame(&mut self, buf: &mut Vec<u8>) -> io::Result<bool>;
    /// The demuxer's tag in stderr lines: `y4m` or `raw`.
    fn tag(&self) -> &'static str;
    /// Whole frames in an input of `len` bytes (for the progress line's total).
    fn frames_in(&self, len: u64) -> u64;
}

/// Replaces `buf` with the next `n` bytes; `false` if the input ends first. The buffer
/// grows with the data actually read, so a header naming a huge frame cannot make the
/// reader allocate more than the input holds.
pub fn read_frame_bytes<R: Read>(r: &mut R, n: usize, buf: &mut Vec<u8>) -> io::Result<bool> {
    buf.clear();
    r.take(n as u64).read_to_end(buf)?;
    Ok(buf.len() == n)
}

/// Reads exactly `buf.len()` bytes; `false` if the input ends first (at any point).
pub fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<bool> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..]) {
            Ok(0) => return Ok(false),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}
