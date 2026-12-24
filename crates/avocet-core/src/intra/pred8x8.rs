//! Intra_8x8 luma prediction (8.3.2.2): the reference sample filtering of 8.3.2.2.1, then
//! the nine modes of 8.3.2.2.2-8.3.2.2.10 on the filtered samples p′.

use super::{Edges, Line, avg2, avg3, grid, w13};

/// Edges of an 8x8 block: `top` holds p[0..15, -1] after the substitution of p[7, -1] for an
/// unavailable top-right (8.3.2.2), so `has_top` covers all sixteen samples.
pub type Edge8 = Edges<16, 8>;

pub use super::pred4x4::{
    DC, DIAG_DOWN_LEFT, DIAG_DOWN_RIGHT, HORIZONTAL, HORIZONTAL_DOWN, HORIZONTAL_UP, VERTICAL, VERTICAL_LEFT,
    VERTICAL_RIGHT,
};

/// The filtered reference samples p′, with the availability of the unfiltered p.
#[derive(Clone, Copy, Debug)]
pub struct Filtered(Edge8);

/// Whether `mode` may be used with these edges (the "shall be used only when" conditions).
pub fn allowed(mode: u8, e: &Edge8) -> bool {
    match mode {
        VERTICAL | DIAG_DOWN_LEFT | VERTICAL_LEFT => e.has_top,
        HORIZONTAL | HORIZONTAL_UP => e.has_left,
        DC => true,
        DIAG_DOWN_RIGHT | VERTICAL_RIGHT | HORIZONTAL_DOWN => e.has_top && e.has_left && e.has_corner,
        _ => false,
    }
}

/// 8.3.2.2.1 (8-78..8-88).
pub fn filter(e: &Edge8) -> Filtered {
    let mut f = *e;
    let w3 = |a: u8, b: u8| ((3 * u16::from(a) + u16::from(b) + 2) >> 2) as u8;
    if e.has_top {
        f.top[0] = if e.has_corner {
            avg3(e.corner, e.top[0], e.top[1])
        } else {
            w3(e.top[0], e.top[1])
        };
        for x in 1..15 {
            f.top[x] = avg3(e.top[x - 1], e.top[x], e.top[x + 1]);
        }
        f.top[15] = w3(e.top[15], e.top[14]);
    }
    if e.has_corner {
        f.corner = match (e.has_top, e.has_left) {
            (true, true) => avg3(e.top[0], e.corner, e.left[0]),
            (true, false) => w3(e.corner, e.top[0]),
            (false, true) => w3(e.corner, e.left[0]),
            (false, false) => e.corner,
        };
    }
    if e.has_left {
        f.left[0] = if e.has_corner {
            avg3(e.corner, e.left[0], e.left[1])
        } else {
            w3(e.left[0], e.left[1])
        };
        for y in 1..7 {
            f.left[y] = avg3(e.left[y - 1], e.left[y], e.left[y + 1]);
        }
        f.left[7] = w3(e.left[7], e.left[6]);
    }
    Filtered(f)
}

/// The 64 prediction samples, row-major (`8 * y + x`). The mode must be `allowed`.
pub fn predict(mode: u8, f: &Filtered) -> [u8; 64] {
    let e = &f.0;
    assert!(allowed(mode, e), "Intra_8x8 mode {mode} used without its neighbours");
    let p = Line::of(e);
    let (t, s) = (|k| p.t(k), |k| p.s(k));
    match mode {
        VERTICAL => grid(8, |x, _| t(x)),
        HORIZONTAL => grid(8, |_, y| s(y)),
        DC => [dc(e); 64],
        DIAG_DOWN_LEFT => grid(8, |x, y| match (x, y) {
            (7, 7) => w13(t(14), t(15)),
            _ => avg3(t(x + y), t(x + y + 1), t(x + y + 2)),
        }),
        DIAG_DOWN_RIGHT => grid(8, |x, y| avg3(t(x - y - 2), t(x - y - 1), t(x - y))),
        VERTICAL_RIGHT => grid(8, |x, y| match 2 * x - y {
            z if z >= 0 && z % 2 == 0 => avg2(t(x - (y >> 1) - 1), t(x - (y >> 1))),
            z if z >= 0 => avg3(t(x - (y >> 1) - 2), t(x - (y >> 1) - 1), t(x - (y >> 1))),
            -1 => avg3(s(0), s(-1), t(0)),
            _ => avg3(s(y - 2 * x - 1), s(y - 2 * x - 2), s(y - 2 * x - 3)),
        }),
        HORIZONTAL_DOWN => grid(8, |x, y| match 2 * y - x {
            z if z >= 0 && z % 2 == 0 => avg2(s(y - (x >> 1) - 1), s(y - (x >> 1))),
            z if z >= 0 => avg3(s(y - (x >> 1) - 2), s(y - (x >> 1) - 1), s(y - (x >> 1))),
            -1 => avg3(s(0), s(-1), t(0)),
            _ => avg3(t(x - 2 * y - 1), t(x - 2 * y - 2), t(x - 2 * y - 3)),
        }),
        VERTICAL_LEFT => grid(8, |x, y| match y % 2 {
            0 => avg2(t(x + (y >> 1)), t(x + (y >> 1) + 1)),
            _ => avg3(t(x + (y >> 1)), t(x + (y >> 1) + 1), t(x + (y >> 1) + 2)),
        }),
        _ => grid(8, |x, y| match x + 2 * y {
            z if z <= 12 && z % 2 == 0 => avg2(s(y + (x >> 1)), s(y + (x >> 1) + 1)),
            z if z <= 11 => avg3(s(y + (x >> 1)), s(y + (x >> 1) + 1), s(y + (x >> 1) + 2)),
            13 => w13(s(6), s(7)),
            _ => s(7),
        }),
    }
}

/// 8-91..8-94, on p′ with the availability of p.
fn dc(e: &Edge8) -> u8 {
    let top: u16 = e.top[..8].iter().map(|&v| u16::from(v)).sum();
    let left: u16 = e.left.iter().map(|&v| u16::from(v)).sum();
    match (e.has_top, e.has_left) {
        (true, true) => ((top + left + 8) >> 4) as u8,
        (false, true) => ((left + 4) >> 3) as u8,
        (true, false) => ((top + 4) >> 3) as u8,
        (false, false) => 128,
    }
}
