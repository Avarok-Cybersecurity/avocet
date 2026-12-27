//! The bench driver's y4m input, streamed frame by frame.

use crate::fail;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};

/// A y4m clip read one frame at a time into a buffer the caller reuses, as x264 reads its
/// input: no whole-clip read and no per-frame copy (design 22.3).
pub struct Y4m {
    input: BufReader<File>,
    pub width: usize,
    pub height: usize,
    pub fps: (u32, u32),
    line: Vec<u8>,
}

impl Y4m {
    pub fn open(path: &str) -> Y4m {
        let file = File::open(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let mut input = BufReader::with_capacity(
            std::env::var("AVOCET_EXP_BUF").map_or(1 << 20, |v| v.parse().expect("bytes")),
            file,
        );
        let mut line = Vec::new();
        input
            .read_until(b'\n', &mut line)
            .unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let header = std::str::from_utf8(&line)
            .unwrap_or_else(|_| fail("header not utf-8"))
            .trim_end()
            .to_owned();
        if !header.starts_with("YUV4MPEG2 ") {
            fail("no y4m header");
        }
        let field = |tag: char| {
            header
                .split(' ')
                .find_map(|t| t.strip_prefix(tag))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or_else(|| fail(&format!("y4m header lacks {tag}")))
        };
        let (width, height) = (field('W'), field('H'));
        let fps = header
            .split(' ')
            .find_map(|t| t.strip_prefix('F'))
            .and_then(|v| v.split_once(':'))
            .and_then(|(n, d)| Some((n.parse().ok()?, d.parse().ok()?)))
            .unwrap_or_else(|| fail("y4m header lacks F"));
        if header.split(' ').any(|t| t.starts_with('C') && !t.starts_with("C420")) {
            fail("only 4:2:0 clips are supported");
        }
        Y4m {
            input,
            width,
            height,
            fps,
            line,
        }
    }

    pub fn frame_size(&self) -> usize {
        self.width * self.height + 2 * (self.width / 2) * (self.height / 2)
    }

    /// Reads frame `index` into `buf` (of `frame_size()` bytes); fails if the clip ends first.
    pub fn read_frame(&mut self, index: usize, buf: &mut [u8]) {
        self.line.clear();
        let n = self
            .input
            .read_until(b'\n', &mut self.line)
            .unwrap_or_else(|e| fail(&format!("read: {e}")));
        if n == 0 {
            fail(&format!("clip has {index} frames, more asked"));
        }
        if !self.line.starts_with(b"FRAME") {
            fail(&format!("frame {index}: no FRAME marker"));
        }
        self.input
            .read_exact(buf)
            .unwrap_or_else(|_| fail(&format!("frame {index}: truncated")));
    }
}
