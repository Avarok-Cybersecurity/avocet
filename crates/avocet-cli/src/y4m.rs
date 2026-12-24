//! YUV4MPEG2 input: a pure header parser and a frame reader over `Read`. Only 8-bit 4:2:0
//! progressive streams are accepted; `X` fields are ignored.

use crate::source::{FrameSource, SourceInfo, read_frame_bytes, read_full};
use avocet::Colorspace;
use avocet_core::params::Fps;
use std::fmt;
use std::io::{self, Read};

/// Longest header or FRAME line accepted.
pub const MAX_LINE: usize = 4096;
/// Largest picture accepted (16384 x 16384 luma samples): bounds the frame buffer a header
/// can make the reader allocate. The largest level of Table A-1 is far below it.
pub const MAX_PIXELS: u64 = 1 << 28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Y4mError {
    NotY4m,
    Missing(&'static str),
    BadField(String),
    Unsupported(String),
}

impl fmt::Display for Y4mError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Y4mError::NotY4m => write!(f, "bad sequence header magic"),
            Y4mError::Missing(field) => write!(f, "header has no {field} field"),
            Y4mError::BadField(t) => write!(f, "bad header field {t:?}"),
            Y4mError::Unsupported(t) => write!(f, "{t} is not supported (8-bit 4:2:0 progressive only)"),
        }
    }
}

impl std::error::Error for Y4mError {}

fn ratio(val: &str) -> Option<(u32, u32)> {
    let (n, d) = val.split_once(':')?;
    Some((n.parse().ok()?, d.parse().ok()?))
}

/// Parses the header line (without its newline).
pub fn parse_y4m_header(line: &[u8]) -> Result<SourceInfo, Y4mError> {
    let text = std::str::from_utf8(line).map_err(|_| Y4mError::NotY4m)?;
    let mut fields = text.split(' ');
    if fields.next() != Some("YUV4MPEG2") {
        return Err(Y4mError::NotY4m);
    }
    let (mut w, mut h, mut fps, mut sar) = (None, None, None, (0u16, 0u16));
    for f in fields.filter(|f| !f.is_empty()) {
        let bad = || Y4mError::BadField(f.to_string());
        let (tag, val) = f.split_at(f.chars().next().map_or(0, char::len_utf8));
        match tag {
            "W" => w = Some(val.parse::<u32>().ok().filter(|&v| v > 0).ok_or_else(bad)?),
            "H" => h = Some(val.parse::<u32>().ok().filter(|&v| v > 0).ok_or_else(bad)?),
            "F" => {
                let (num, den) = ratio(val).filter(|(n, d)| *n > 0 && *d > 0).ok_or_else(bad)?;
                fps = Some(Fps { num, den });
            }
            "A" => {
                let (n, d) = ratio(val).ok_or_else(bad)?;
                sar = (
                    u16::try_from(n).map_err(|_| bad())?,
                    u16::try_from(d).map_err(|_| bad())?,
                );
            }
            "C" if !matches!(val, "420" | "420jpeg" | "420paldv" | "420mpeg2") => {
                return Err(Y4mError::Unsupported(format!("colourspace C{val}")));
            }
            "I" if val != "p" && val != "?" => return Err(Y4mError::Unsupported(format!("interlacing I{val}"))),
            _ => {}
        }
    }
    let (width, height) = (w.ok_or(Y4mError::Missing("W"))?, h.ok_or(Y4mError::Missing("H"))?);
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Y4mError::Unsupported(format!("size {width}x{height}")));
    }
    Ok(SourceInfo {
        width,
        height,
        fps,
        sar,
        csp: Colorspace::I420,
    })
}

/// One line without its newline; `None` at a clean end of input or when the input ends
/// inside the line.
fn read_line<R: Read>(r: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut b = [0u8; 1];
    loop {
        if !read_full(r, &mut b)? {
            return Ok(None);
        }
        if b[0] == b'\n' {
            return Ok(Some(line));
        }
        if line.len() == MAX_LINE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "y4m line too long"));
        }
        line.push(b[0]);
    }
}

#[derive(Debug)]
pub struct Y4mSource<R: Read> {
    inner: R,
    info: SourceInfo,
    header_len: u64,
}

impl<R: Read> Y4mSource<R> {
    /// Reads and parses the header.
    pub fn new(mut inner: R) -> io::Result<Self> {
        let line = read_line(&mut inner)?.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "no header"))?;
        let info = parse_y4m_header(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let header_len = line.len() as u64 + 1;
        Ok(Y4mSource {
            inner,
            info,
            header_len,
        })
    }
}

impl<R: Read> FrameSource for Y4mSource<R> {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read_frame(&mut self, buf: &mut Vec<u8>) -> io::Result<bool> {
        let Some(line) = read_line(&mut self.inner)? else {
            return Ok(false);
        };
        if !line.starts_with(b"FRAME") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad frame header"));
        }
        read_frame_bytes(&mut self.inner, self.info.frame_bytes(), buf)
    }

    fn tag(&self) -> &'static str {
        "y4m"
    }

    /// Assumes plain `FRAME` lines, as x264's estimate does.
    fn frames_in(&self, len: u64) -> u64 {
        len.saturating_sub(self.header_len) / (self.info.frame_bytes() as u64 + 6)
    }
}
