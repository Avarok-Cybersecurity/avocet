//! The y4m reader: the header and the frames to encode.

use crate::fail;
use std::io::{BufRead, Read};

pub struct Clip {
    pub width: usize,
    pub height: usize,
    pub fps: (u32, u32),
    pub frames: Vec<Vec<u8>>,
}

/// Reads the header and the first `want` frames only (not the rest of the clip, whose read
/// would add page faults, and their noise, to the instruction counts of bench/instr.py).
pub fn read_y4m(path: &str, want: usize) -> Clip {
    let file = std::fs::File::open(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut r = std::io::BufReader::new(file);
    let mut line = Vec::new();
    r.read_until(b'\n', &mut line)
        .unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let header_bytes = line.strip_suffix(b"\n").unwrap_or_else(|| fail("no y4m header"));
    let header = std::str::from_utf8(header_bytes).unwrap_or_else(|_| fail("header not utf-8"));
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
    let size = width * height + 2 * (width / 2) * (height / 2);
    let mut frames = Vec::with_capacity(want);
    while frames.len() < want {
        line.clear();
        if r.read_until(b'\n', &mut line)
            .unwrap_or_else(|e| fail(&format!("{path}: {e}")))
            == 0
        {
            break;
        }
        if !line.starts_with(b"FRAME") {
            fail("truncated FRAME");
        }
        let mut frame = vec![0; size];
        r.read_exact(&mut frame).unwrap_or_else(|_| fail("truncated frame"));
        frames.push(frame);
    }
    if frames.len() < want {
        fail(&format!("clip has {} frames, {want} asked", frames.len()));
    }
    Clip {
        width,
        height,
        fps,
        frames,
    }
}
