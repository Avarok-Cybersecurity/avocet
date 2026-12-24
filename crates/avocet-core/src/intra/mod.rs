//! Intra prediction (8.3.1-8.3.4) and most-probable-mode derivation (8.3.1.1, 8.3.2.1).
//!
//! Predictors take the neighbouring constructed samples and their availability as an edge
//! value, so the same function serves the encoder's search and its reconstruction.

pub mod chroma;
pub mod modes;
pub mod pred16x16;
pub mod pred4x4;
pub mod pred8x8;

/// Neighbouring samples of an NxN block: `top[x]` is p[x, -1], `left[y]` is p[-1, y],
/// `corner` is p[-1, -1]. Unavailable samples hold an unspecified value.
#[derive(Clone, Copy, Debug)]
pub struct Edges<const T: usize, const L: usize> {
    pub top: [u8; T],
    pub left: [u8; L],
    pub corner: u8,
    pub has_top: bool,
    pub has_left: bool,
    pub has_corner: bool,
}

/// The edges laid out as one line, p[-1, L-1..0], p[-1, -1], p[0..T-1, -1], so that the
/// directional modes read any sample, the corner included, by plain indexing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    s: [u8; 25],
    l: usize,
}

impl Line {
    pub(crate) fn of<const T: usize, const L: usize>(e: &Edges<T, L>) -> Line {
        let mut s = [0u8; 25];
        for (y, &v) in e.left.iter().enumerate() {
            s[L - 1 - y] = v;
        }
        s[L] = e.corner;
        s[L + 1..L + 1 + T].copy_from_slice(&e.top);
        Line { s, l: L }
    }

    /// p[k, -1] for k >= -1, and below that p[-1, -2 - k] (the line continues down the left).
    #[inline]
    pub(crate) fn t(&self, k: i32) -> u8 {
        self.s[(self.l as i32 + 1 + k) as usize]
    }

    /// p[-1, k] for k >= -1.
    #[inline]
    pub(crate) fn s(&self, k: i32) -> u8 {
        self.s[(self.l as i32 - 1 - k) as usize]
    }
}

/// An N x N block, row-major, from a function of (x, y) (rows of a zeroed array rather than
/// `array::from_fn`, which builds element by element).
#[inline]
pub(crate) fn grid<const NN: usize>(n: usize, f: impl Fn(i32, i32) -> u8) -> [u8; NN] {
    let mut out = [0u8; NN];
    for (y, row) in out.chunks_exact_mut(n).enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            *v = f(x as i32, y as i32);
        }
    }
    out
}

/// (a + 3 b + 2) >> 2, the last sample of the diagonal-down-left and horizontal-up modes.
#[inline]
pub(crate) fn w13(a: u8, b: u8) -> u8 {
    ((u16::from(a) + 3 * u16::from(b) + 2) >> 2) as u8
}

/// Round-half-up averages used throughout 8.3.
#[inline]
pub(crate) fn avg2(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b) + 1) >> 1) as u8
}

#[inline]
pub(crate) fn avg3(a: u8, b: u8, c: u8) -> u8 {
    ((u16::from(a) + 2 * u16::from(b) + u16::from(c) + 2) >> 2) as u8
}

#[inline]
pub(crate) fn clip1(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// Plane prediction value shared by 8-122 and 8-144.
pub(crate) fn plane_sample(a: i32, b: i32, c: i32, dx: i32, dy: i32) -> u8 {
    clip1((a + b * dx + c * dy + 16) >> 5)
}
