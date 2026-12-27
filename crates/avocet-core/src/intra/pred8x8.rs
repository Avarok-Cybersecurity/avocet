//! Intra_8x8 luma prediction (8.3.2.2): the reference sample filtering of 8.3.2.2.1, then
//! the nine modes of 8.3.2.2.2-8.3.2.2.10 on the filtered samples p′.

use super::{Edges, avg2, avg3, w13};

/// Edges of an 8x8 block: `top` holds p[0..15, -1] after the substitution of p[7, -1] for an
/// unavailable top-right (8.3.2.2), so `has_top` covers all sixteen samples.
pub type Edge8 = Edges<16, 8>;

pub use super::pred4x4::{
    DC, DIAG_DOWN_LEFT, DIAG_DOWN_RIGHT, HORIZONTAL, HORIZONTAL_DOWN, HORIZONTAL_UP, VERTICAL, VERTICAL_LEFT,
    VERTICAL_RIGHT,
};

/// The filtered reference samples p′, with the availability of the unfiltered p, and p′ as
/// one line (p′[-1, 7..0], p′[-1, -1], p′[0..15, -1]; `pred4x4::Line` does the same for 4x4) with the two- and
/// three-tap averages along it, computed once for all nine modes. Every directional sample is
/// one of those averages, so a mode's rows are slices of them or, for the three modes that
/// mix the two, of a short line gathered from them (`LINES`).
#[derive(Clone, Copy, Debug)]
pub struct Filtered {
    e: Edge8,
    /// `[avg2 | avg3 | p′ | HU's last sample]`: a2[i] = avg2(line[i], line[i + 1]) and
    /// a3[i] = avg3(line[i - 1], line[i], line[i + 1]).
    u: [u8; U],
}

/// Samples on the line, and the line's index of p′[-1, -1].
const N: usize = 25;
const C: usize = 8;
const A2: usize = 0;
const A3: usize = N;
const RAW: usize = 2 * N;
const HU_LAST: usize = 3 * N;
const U: usize = 3 * N + 1;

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
    Filtered { e: f, u: averages(&f) }
}

fn averages(f: &Edge8) -> [u8; U] {
    let mut u = [0u8; U];
    let line = &mut u[RAW..RAW + N];
    for (y, &v) in f.left.iter().enumerate() {
        line[C - 1 - y] = v;
    }
    line[C] = f.corner;
    line[C + 1..].copy_from_slice(&f.top);
    let mut a2 = [0u8; N];
    let mut a3 = [0u8; N];
    for i in 0..N - 1 {
        a2[i] = avg2(u[RAW + i], u[RAW + i + 1]);
    }
    for i in 1..N - 1 {
        a3[i] = avg3(u[RAW + i - 1], u[RAW + i], u[RAW + i + 1]);
    }
    u[A2..A2 + N].copy_from_slice(&a2);
    u[A3..A3 + N].copy_from_slice(&a3);
    u[HU_LAST] = w13(u[RAW + 1], u[RAW]);
    u
}

/// The index into `Filtered::u` of sample (x, y) of vertical-right, horizontal-down and
/// horizontal-up (8-85..8-90 of 8.3.2.2.7, .8 and .10 on the line: p′[x, -1] is line[C + 1 + x],
/// p′[-1, y] is line[C - 1 - y]).
const fn gather(mode: u8, x: i32, y: i32) -> usize {
    let c = C as i32;
    let i = match mode {
        VERTICAL_RIGHT => match 2 * x - y {
            z if z >= 0 && z % 2 == 0 => A2 as i32 + c + x - (y >> 1),
            z if z >= 0 => A3 as i32 + c + x - (y >> 1),
            z => A3 as i32 + c + 1 + z,
        },
        HORIZONTAL_DOWN => match 2 * y - x {
            z if z >= 0 && z % 2 == 0 => A2 as i32 + c - 1 - y + (x >> 1),
            z if z >= 0 => A3 as i32 + c - y + (x >> 1),
            z => A3 as i32 + c - 1 - z,
        },
        _ => match x + 2 * y {
            z if z <= 12 && z % 2 == 0 => A2 as i32 + c - 2 - y - (x >> 1),
            z if z <= 11 => A3 as i32 + c - 2 - y - (x >> 1),
            13 => HU_LAST as i32,
            _ => RAW as i32,
        },
    };
    assert!(i >= 0 && i < U as i32, "every sample is on the line");
    i as usize
}

/// Samples on a `line`, and where its row `y` starts: vertical-right moves one sample along
/// per two rows (even rows on the first eleven samples, odd rows on the rest), the other two
/// modes two samples per row.
const LINE: usize = 22;

const fn start(mode: u8, y: usize) -> usize {
    match mode {
        VERTICAL_RIGHT => 11 * (y % 2) + 3 - y / 2,
        HORIZONTAL_DOWN => 14 - 2 * y,
        _ => 2 * y,
    }
}

/// The indices into `Filtered::u` of the samples whose windows of eight are the rows of
/// `mode`. Compiling proves it: every sample of every row must be the one `gather` gives.
const fn line(mode: u8) -> [u8; LINE] {
    const UNSET: u8 = u8::MAX;
    let mut l = [UNSET; LINE];
    let mut n = 0;
    while n < 64 {
        let (at, i) = (
            start(mode, n / 8) + n % 8,
            gather(mode, (n % 8) as i32, (n / 8) as i32) as u8,
        );
        assert!(l[at] == UNSET || l[at] == i, "the rows are windows of one line");
        l[at] = i;
        n += 1;
    }
    l
}

/// `line` for vertical-right, horizontal-down and horizontal-up, in that order.
const LINES: [[u8; LINE]; 3] = [line(VERTICAL_RIGHT), line(HORIZONTAL_DOWN), line(HORIZONTAL_UP)];

/// Eight rows, row `y` the eight samples of `u` from `start(y)`.
fn rows<const M: usize>(u: &[u8; M], start: impl Fn(usize) -> usize) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (y, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        row.copy_from_slice(&u[start(y)..start(y) + 8]);
    }
    out
}

/// The 64 prediction samples, row-major (`8 * y + x`). The mode must be `allowed`.
pub fn predict(mode: u8, f: &Filtered) -> [u8; 64] {
    assert!(allowed(mode, &f.e), "Intra_8x8 mode {mode} used without its neighbours");
    let u = &f.u;
    match mode {
        VERTICAL => rows(u, |_| RAW + C + 1),
        HORIZONTAL => {
            let mut out = [0u8; 64];
            for (y, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                row.fill(u[RAW + C - 1 - y]);
            }
            out
        }
        DC => [dc(&f.e); 64],
        DIAG_DOWN_LEFT => {
            // a3 ends one short of the line; the last sample is 8-83's other weighting.
            let mut out = [0u8; 64];
            for (y, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let w = if y == 7 { 7 } else { 8 };
                row[..w].copy_from_slice(&u[A3 + C + 2 + y..A3 + C + 2 + y + w]);
            }
            out[63] = w13(u[RAW + C + 15], u[RAW + C + 16]);
            out
        }
        DIAG_DOWN_RIGHT => rows(u, |y| A3 + C - y),
        VERTICAL_LEFT => rows(u, |y| {
            if y % 2 == 0 {
                A2 + C + 1 + y / 2
            } else {
                A3 + C + 2 + y / 2
            }
        }),
        _ => {
            let l = &LINES[match mode {
                VERTICAL_RIGHT => 0,
                HORIZONTAL_DOWN => 1,
                _ => 2,
            }];
            rows(&l.map(|i| u[usize::from(i)]), |y| start(mode, y))
        }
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
