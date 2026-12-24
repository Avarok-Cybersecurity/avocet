//! Raw planar input: frames of the `--input-res` size and `--input-csp` layout, back to back.

use crate::source::{FrameSource, SourceInfo, read_frame_bytes};
use std::io::{self, Read};

#[derive(Debug)]
pub struct RawSource<R: Read> {
    inner: R,
    info: SourceInfo,
}

impl<R: Read> RawSource<R> {
    pub fn new(inner: R, info: SourceInfo) -> Self {
        RawSource { inner, info }
    }
}

impl<R: Read> FrameSource for RawSource<R> {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read_frame(&mut self, buf: &mut Vec<u8>) -> io::Result<bool> {
        read_frame_bytes(&mut self.inner, self.info.frame_bytes(), buf)
    }

    fn tag(&self) -> &'static str {
        "raw"
    }

    fn frames_in(&self, len: u64) -> u64 {
        len / (self.info.frame_bytes() as u64).max(1)
    }
}
