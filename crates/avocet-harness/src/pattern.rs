//! Synthetic I420 content and cropping. Patterns are deterministic functions of their
//! parameters, chosen to stress different paths: noise (large levels at low QP, every
//! coefficient), gradients (smooth, plane prediction), and sharp checkerboards (deblocking).

use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Noise { seed: u32 },
    Gradient,
    Checker { cell: u32 },
}

impl FromStr for Pattern {
    type Err = String;

    /// `noise:<seed>`, `gradient`, `checker:<cell size>`.
    fn from_str(s: &str) -> Result<Pattern, String> {
        let (name, arg) = s.split_once(':').unwrap_or((s, ""));
        let num = |a: &str| a.parse::<u32>().map_err(|_| format!("pattern {s:?}: bad number {a:?}"));
        match name {
            "noise" => Ok(Pattern::Noise { seed: num(arg)? }),
            "gradient" if arg.is_empty() => Ok(Pattern::Gradient),
            "checker" => Ok(Pattern::Checker { cell: num(arg)?.max(1) }),
            _ => Err(format!(
                "unknown pattern {s:?} (noise:<seed>, gradient, checker:<cell>)"
            )),
        }
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Pattern::Noise { seed } => write!(f, "noise:{seed}"),
            Pattern::Gradient => write!(f, "gradient"),
            Pattern::Checker { cell } => write!(f, "checker:{cell}"),
        }
    }
}

fn xorshift(mut x: u32) -> u32 {
    x ^= x << 13;
    x ^= x >> 17;
    x ^ (x << 5)
}

fn sample(p: Pattern, plane: u32, x: u32, y: u32, frame: u32) -> u8 {
    match p {
        Pattern::Noise { seed } => {
            let h = xorshift(seed ^ 0x9e37_79b9 ^ (plane << 28) ^ (frame << 20) ^ (y << 11) ^ x);
            (xorshift(h.wrapping_mul(0x85eb_ca6b)) >> 24) as u8
        }
        Pattern::Gradient => ((x * 3 + y * 2 + frame * 7 + plane * 40) % 256) as u8,
        Pattern::Checker { cell } => {
            if ((x / cell) + (y / cell) + frame + plane).is_multiple_of(2) {
                235
            } else {
                16
            }
        }
    }
}

/// One frame of `p` as contiguous I420.
pub fn render(p: Pattern, width: u32, height: u32, frame: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 3 / 2) as usize);
    for (plane, (w, h)) in [(width, height), (width / 2, height / 2), (width / 2, height / 2)]
        .into_iter()
        .enumerate()
    {
        for y in 0..h {
            out.extend((0..w).map(|x| sample(p, plane as u32, x, y, frame)));
        }
    }
    out
}

/// The `w` x `h` window at even (x0, y0) of an I420 frame of `src_w` x `src_h`.
pub fn crop_i420(frame: &[u8], src_w: usize, src_h: usize, x0: usize, y0: usize, w: usize, h: usize) -> Vec<u8> {
    assert!(
        x0.is_multiple_of(2) && y0.is_multiple_of(2) && x0 + w <= src_w && y0 + h <= src_h,
        "crop window outside the frame"
    );
    let mut out = Vec::with_capacity(w * h * 3 / 2);
    for y in 0..h {
        out.extend_from_slice(&frame[(y0 + y) * src_w + x0..][..w]);
    }
    let luma = src_w * src_h;
    for c in 0..2 {
        let base = luma + c * luma / 4;
        for y in 0..h / 2 {
            out.extend_from_slice(&frame[base + (y0 / 2 + y) * (src_w / 2) + x0 / 2..][..w / 2]);
        }
    }
    out
}
