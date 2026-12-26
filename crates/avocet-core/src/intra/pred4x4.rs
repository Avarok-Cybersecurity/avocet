//! Intra_4x4 luma prediction (8.3.1.2.1-8.3.1.2.9).

use super::{Edges, avg2, avg3};
use crate::analysis::cost::satd4x4_of;
use crate::kernels::Kernels;

/// Edges of a 4x4 block: `top` holds p[0..7, -1] after the substitution of p[3, -1] for an
/// unavailable top-right (8.3.1.2), so `has_top` covers all eight samples.
pub type Edge4 = Edges<8, 4>;

pub const VERTICAL: u8 = 0;
pub const HORIZONTAL: u8 = 1;
pub const DC: u8 = 2;
pub const DIAG_DOWN_LEFT: u8 = 3;
pub const DIAG_DOWN_RIGHT: u8 = 4;
pub const VERTICAL_RIGHT: u8 = 5;
pub const HORIZONTAL_DOWN: u8 = 6;
pub const VERTICAL_LEFT: u8 = 7;
pub const HORIZONTAL_UP: u8 = 8;

/// Whether `mode` may be used with these edges (the "shall be used only when" conditions).
pub fn allowed(mode: u8, e: &Edge4) -> bool {
    match mode {
        VERTICAL | DIAG_DOWN_LEFT | VERTICAL_LEFT => e.has_top,
        HORIZONTAL | HORIZONTAL_UP => e.has_left,
        DC => true,
        DIAG_DOWN_RIGHT | VERTICAL_RIGHT | HORIZONTAL_DOWN => e.has_top && e.has_left && e.has_corner,
        _ => false,
    }
}

/// The edge samples on one line, so that every directional sample is one entry:
/// `[L3, L3, L2, L1, L0, C, T0..T7, T7]` with the end samples repeated (8-52 and 8-79 are
/// the filters with a repeated end sample).
const LINE: usize = 15;
const CORNER: i32 = 5;
const fn top(i: i32) -> i32 {
    CORNER + 1 + i
}
const fn left(j: i32) -> i32 {
    CORNER - 1 - j
}

/// Where sample (x, y) of a mode comes from: the line itself, the two-tap average of entries
/// k and k + 1, or the three-tap filter centred on k.
#[derive(Clone, Copy)]
enum Tap {
    Line(i32),
    Avg2(i32),
    Avg3(i32),
    Dc,
}

/// 8.3.1.2.1-8.3.1.2.9 as taps on the line. Positions -1 of `top` and `left` are the corner.
const fn tap(mode: u8, x: i32, y: i32) -> Tap {
    match mode {
        VERTICAL => Tap::Line(top(x)),
        HORIZONTAL => Tap::Line(left(y)),
        DC => Tap::Dc,
        DIAG_DOWN_LEFT => Tap::Avg3(top(if x == 3 && y == 3 { 7 } else { x + y + 1 })),
        DIAG_DOWN_RIGHT if x > y => Tap::Avg3(top(x - y - 1)),
        DIAG_DOWN_RIGHT if x < y => Tap::Avg3(left(y - x - 1)),
        DIAG_DOWN_RIGHT => Tap::Avg3(CORNER),
        VERTICAL_RIGHT => match 2 * x - y {
            0 | 2 | 4 | 6 => Tap::Avg2(top(x - (y >> 1) - 1)),
            1 | 3 | 5 => Tap::Avg3(top(x - (y >> 1) - 1)),
            -1 => Tap::Avg3(CORNER),
            _ => Tap::Avg3(left(y - 2)),
        },
        HORIZONTAL_DOWN => match 2 * y - x {
            0 | 2 | 4 | 6 => Tap::Avg2(left(y - (x >> 1))),
            1 | 3 | 5 => Tap::Avg3(left(y - (x >> 1) - 1)),
            -1 => Tap::Avg3(CORNER),
            _ => Tap::Avg3(top(x - 2)),
        },
        VERTICAL_LEFT if y % 2 == 0 => Tap::Avg2(top(x + (y >> 1))),
        VERTICAL_LEFT => Tap::Avg3(top(x + (y >> 1) + 1)),
        _ => match x + 2 * y {
            0 | 2 | 4 => Tap::Avg2(left(y + (x >> 1) + 1)),
            1 | 3 => Tap::Avg3(left(y + (x >> 1) + 1)),
            5 => Tap::Avg3(left(3)),
            _ => Tap::Line(left(3)),
        },
    }
}

/// Index into `Line::v` (line, then two-tap, then three-tap values) of each mode's samples;
/// DC reads entry `DC_ENTRY`, which holds its one value.
pub const TAPS: [[u8; 16]; 9] = {
    let mut out = [[0u8; 16]; 9];
    let mut mode = 0;
    while mode < 9 {
        let mut n = 0;
        while n < 16 {
            let (x, y) = ((n % 4) as i32, (n / 4) as i32);
            out[mode][n] = match tap(mode as u8, x, y) {
                Tap::Line(k) => k as u8,
                Tap::Avg2(k) => (16 + k) as u8,
                Tap::Avg3(k) => (32 + k) as u8,
                Tap::Dc => DC_ENTRY as u8,
            };
            n += 1;
        }
        mode += 1;
    }
    out
};

/// The entry of `Line::v` past the line (15 samples) that holds the DC value.
const DC_ENTRY: usize = LINE;

/// The edges of one block prepared once for all nine modes: every sample of every mode is
/// one entry of `v` (`TAPS`).
#[derive(Clone, Copy, Debug)]
pub struct Line {
    v: [u8; 48],
    edge: Edge4,
}

impl Line {
    pub fn new(e: &Edge4) -> Line {
        let mut l = [0u8; LINE];
        l[0] = e.left[3];
        for j in 0..4 {
            l[left(j as i32) as usize] = e.left[j];
        }
        l[CORNER as usize] = e.corner;
        l[top(0) as usize..top(8) as usize].copy_from_slice(&e.top);
        l[LINE - 1] = e.top[7];
        let mut v = [0u8; 48];
        v[..LINE].copy_from_slice(&l);
        for k in 0..LINE - 1 {
            v[16 + k] = avg2(l[k], l[k + 1]);
        }
        for k in 1..LINE - 1 {
            v[32 + k] = avg3(l[k - 1], l[k], l[k + 1]);
        }
        v[DC_ENTRY] = dc(e);
        Line { v, edge: *e }
    }

    /// The 16 prediction samples of `mode`, row-major. The mode must be `allowed`.
    pub fn predict(&self, mode: u8) -> [u8; 16] {
        assert!(
            allowed(mode, &self.edge),
            "Intra_4x4 mode {mode} used without its neighbours"
        );
        let taps = &TAPS[usize::from(mode)];
        core::array::from_fn(|n| self.v[usize::from(taps[n])])
    }

    /// The SATD of `s` against every mode's prediction, by mode; entries of modes that are not
    /// `allowed` are meaningless.
    pub fn satd_all(&self, s: &[u8; 16], k: &Kernels) -> [u32; 9] {
        k.intra4x4_satd(s, &self.v, &TAPS)
    }
}

/// `Kernels::intra4x4_satd` without SIMD: each mode's prediction gathered from `v` by `taps`,
/// then its 4x4 SATD.
pub fn satd_all(s: &[u8; 16], v: &[u8; 48], taps: &[[u8; 16]; 9]) -> [u32; 9] {
    taps.map(|t| satd4x4_of(s, &t.map(|i| v[usize::from(i)])))
}

/// The 16 prediction samples, row-major (`4 * y + x`). The mode must be `allowed`.
pub fn predict(mode: u8, e: &Edge4) -> [u8; 16] {
    Line::new(e).predict(mode)
}

fn dc(e: &Edge4) -> u8 {
    let top: u16 = e.top[..4].iter().map(|&v| u16::from(v)).sum();
    let left: u16 = e.left.iter().map(|&v| u16::from(v)).sum();
    match (e.has_top, e.has_left) {
        (true, true) => ((top + left + 4) >> 3) as u8,
        (false, true) => ((left + 2) >> 2) as u8,
        (true, false) => ((top + 2) >> 2) as u8,
        (false, false) => 128,
    }
}
