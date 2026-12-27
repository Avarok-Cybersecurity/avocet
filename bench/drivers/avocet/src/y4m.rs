//! The bench driver's y4m input, mapped into memory and read frame by frame.

use crate::fail;
use memmap2::Mmap;
use std::fs::File;

/// A y4m clip mapped read-only, its frames handed out in place, as x264 reads its input (one
/// read-only private mapping per frame, seen with strace): no read into a buffer, so the only
/// copy of a frame is the encoder's own (design 22.3).
pub struct Y4m {
    map: Mmap,
    /// Where the next frame's FRAME line starts.
    at: usize,
    pub width: usize,
    pub height: usize,
    pub fps: (u32, u32),
}

impl Y4m {
    pub fn open(path: &str) -> Y4m {
        let file = File::open(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        // SAFETY: the clip is benchmark input that nothing writes or truncates while it is mapped.
        let map = unsafe { Mmap::map(&file) }.unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let end = line_end(&map, 0).unwrap_or_else(|| fail("no y4m header"));
        let header = std::str::from_utf8(&map[..end])
            .unwrap_or_else(|_| fail("header not utf-8"))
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
            map,
            at: end + 1,
            width,
            height,
            fps,
        }
    }

    pub fn frame_size(&self) -> usize {
        self.width * self.height + 2 * (self.width / 2) * (self.height / 2)
    }

    /// Frame `index`, the next one, in place; fails if the clip ends first.
    pub fn next_frame(&mut self, index: usize) -> &[u8] {
        let end = line_end(&self.map, self.at).unwrap_or_else(|| fail(&format!("clip has {index} frames, more asked")));
        if !self.map[self.at..end].starts_with(b"FRAME") {
            fail(&format!("frame {index}: no FRAME marker"));
        }
        let (start, size) = (end + 1, self.frame_size());
        if self.map.len() < start + size {
            fail(&format!("frame {index}: truncated"));
        }
        self.at = start + size;
        &self.map[start..start + size]
    }
}

/// The position of the newline that ends the line starting at `from`.
fn line_end(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?.iter().position(|&b| b == b'\n').map(|n| from + n)
}
