//! The lookahead's intra cost of an 8x8 half-resolution block: the least 8x8 SATD of the
//! block against its DC, vertical and horizontal predictions, from one Hadamard transform
//! of the block.
//!
//! The 4x4 Hadamard H is linear, so H(src - pred) = H(src) - H(pred), and each prediction's
//! transform has few non-zero coefficients: a flat block only W00 = 16 dc; a block whose
//! columns are constant (vertical) only row 0, 4 H1(top); a block whose rows are constant
//! (horizontal) only column 0, 4 H1(left), H1 being the 4-point transform. Each SATD is then
//! the sum of |H(src)| with those few coefficients replaced, halved, which is exactly what
//! the SATD kernels compute from the residual.

const B: usize = 8;

/// The 4-point Hadamard, in the order [x0+x1+x2+x3, x0+x1-x2-x3, x0-x1-x2+x3, x0-x1+x2-x3].
/// Any fixed order serves: only sums of magnitudes are read.
#[inline(always)]
fn h4([a, b, c, d]: [i32; 4]) -> [i32; 4] {
    let (s0, s1, d0, d1) = (a + b, c + d, a - b, c - d);
    [s0 + s1, s0 - s1, d0 - d1, d0 + d1]
}

/// H S H of the 4x4 block at (4 bx, 4 by) of `src`, row-major.
#[inline(always)]
fn transform(src: &[u8; B * B], bx: usize, by: usize) -> [[i32; 4]; 4] {
    let rows: [[i32; 4]; 4] = core::array::from_fn(|r| {
        let at = (4 * by + r) * B + 4 * bx;
        h4(core::array::from_fn(|c| i32::from(src[at + c])))
    });
    let mut out = [[0i32; 4]; 4];
    for c in 0..4 {
        let col = h4([rows[0][c], rows[1][c], rows[2][c], rows[3][c]]);
        for (r, v) in col.into_iter().enumerate() {
            out[r][c] = v;
        }
    }
    out
}

/// The 4-point transform of four edge samples, times 4: the non-zero row (or column) of the
/// transform of a block predicted from them.
fn edge4(e: &[u8]) -> [i32; 4] {
    h4(core::array::from_fn(|i| i32::from(e[i]))).map(|v| 4 * v)
}

/// The least SATD of `src` against its DC prediction `dc` and, where the edges exist, its
/// vertical (from `top`) and horizontal (from `left`) predictions.
pub(super) fn intra_cost(src: &[u8; B * B], dc: u8, top: Option<&[u8; B]>, left: Option<&[u8; B]>) -> u32 {
    let (mut c_dc, mut c_v, mut c_h) = (0u32, 0u32, 0u32);
    for by in 0..2 {
        for bx in 0..2 {
            let t = transform(src, bx, by);
            let all: u32 = t.iter().flatten().map(|v| v.unsigned_abs()).sum();
            c_dc += all - t[0][0].unsigned_abs() + (t[0][0] - 16 * i32::from(dc)).unsigned_abs();
            if let Some(top) = top {
                let p = edge4(&top[4 * bx..]);
                let row: u32 = t[0].iter().map(|v| v.unsigned_abs()).sum();
                let diff: u32 = t[0].iter().zip(p).map(|(&v, q)| (v - q).unsigned_abs()).sum();
                c_v += all - row + diff;
            }
            if let Some(left) = left {
                let p = edge4(&left[4 * by..]);
                let col: u32 = t.iter().map(|r| r[0].unsigned_abs()).sum();
                let diff: u32 = t.iter().zip(p).map(|(r, q)| (r[0] - q).unsigned_abs()).sum();
                c_h += all - col + diff;
            }
        }
    }
    let mut best = c_dc;
    if top.is_some() {
        best = best.min(c_v);
    }
    if left.is_some() {
        best = best.min(c_h);
    }
    best / 2
}
