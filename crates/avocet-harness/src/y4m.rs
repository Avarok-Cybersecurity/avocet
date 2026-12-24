//! YUV4MPEG2 input (8-bit 4:2:0 only): a pure header parser and a frame reader over `Read`.

use std::fmt;
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Y4mInfo {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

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
            Y4mError::NotY4m => write!(f, "not a YUV4MPEG2 stream"),
            Y4mError::Missing(field) => write!(f, "y4m header has no {field} field"),
            Y4mError::BadField(t) => write!(f, "y4m header field {t:?} does not parse"),
            Y4mError::Unsupported(t) => write!(f, "y4m {t} is not supported (8-bit 4:2:0 progressive only)"),
        }
    }
}

impl std::error::Error for Y4mError {}

/// Parses the header line (without its newline).
pub fn parse_header(line: &[u8]) -> Result<Y4mInfo, Y4mError> {
    let text = std::str::from_utf8(line).map_err(|_| Y4mError::NotY4m)?;
    let mut fields = text.split(' ');
    if fields.next() != Some("YUV4MPEG2") {
        return Err(Y4mError::NotY4m);
    }
    let (mut w, mut h, mut fps) = (None, None, None);
    for f in fields.filter(|f| !f.is_empty()) {
        let bad = || Y4mError::BadField(f.to_string());
        let (tag, val) = f.split_at(1);
        match tag {
            "W" => w = Some(val.parse::<u32>().map_err(|_| bad())?),
            "H" => h = Some(val.parse::<u32>().map_err(|_| bad())?),
            "F" => {
                let (n, d) = val.split_once(':').ok_or_else(bad)?;
                fps = Some((
                    n.parse::<u32>().map_err(|_| bad())?,
                    d.parse::<u32>().map_err(|_| bad())?,
                ));
            }
            "C" if !matches!(val, "420" | "420jpeg" | "420paldv" | "420mpeg2") => {
                return Err(Y4mError::Unsupported(format!("colourspace C{val}")));
            }
            "I" if val != "p" && val != "?" => return Err(Y4mError::Unsupported(format!("interlacing I{val}"))),
            _ => {}
        }
    }
    let (fps_num, fps_den) = fps.ok_or(Y4mError::Missing("F (frame rate)"))?;
    Ok(Y4mInfo {
        width: w.ok_or(Y4mError::Missing("W"))?,
        height: h.ok_or(Y4mError::Missing("H"))?,
        fps_num,
        fps_den,
    })
}

/// Reads the header, then frames of `width * height * 3 / 2` bytes.
#[derive(Debug)]
pub struct Y4mReader<R: Read> {
    inner: R,
    info: Y4mInfo,
}

fn read_line<R: Read>(r: &mut R, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut b = [0u8; 1];
    loop {
        if r.read(&mut b)? == 0 {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        if b[0] == b'\n' {
            return Ok(Some(line));
        }
        line.push(b[0]);
        if line.len() > limit {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "y4m header line too long"));
        }
    }
}

impl<R: Read> Y4mReader<R> {
    pub fn new(mut inner: R) -> io::Result<Self> {
        let line = read_line(&mut inner, 4096)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        let info = parse_header(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Y4mReader { inner, info })
    }

    pub fn info(&self) -> &Y4mInfo {
        &self.info
    }

    /// The next frame as contiguous I420, or `None` at the end of the stream.
    pub fn read_frame(&mut self) -> io::Result<Option<Vec<u8>>> {
        let Some(line) = read_line(&mut self.inner, 4096)? else {
            return Ok(None);
        };
        if !line.starts_with(b"FRAME") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "y4m frame header missing"));
        }
        let size = self.info.width as usize * self.info.height as usize * 3 / 2;
        let mut frame = vec![0u8; size];
        self.inner.read_exact(&mut frame)?;
        Ok(Some(frame))
    }
}
