//! The lookahead's intra cost of an 8x8 half-resolution block: the least SATD of the block
//! against its DC, vertical and horizontal predictions, from one Hadamard transform of the
//! block.
//!
//! SATD is a sum over 4x4 blocks of |H (src - pred) H^T|, halved. H is linear, and each
//! prediction's transform has few coefficients that are not zero: DC only the first, 16 dc;
//! vertical (every row the top edge) only the first row, 4 H top; horizontal only the first
//! column, 4 H left. So each SATD is the sum of the block's own magnitudes with those few
//! replaced, and equals the kernels' to the unit.
//!
//! Two 4x4 blocks side by side fill eight i16 lanes. A coefficient of samples is at most
//! 16 * 255, and its difference from a prediction's twice that at most.

const B: usize = 8;
type Row = [i16; B];

/// One butterfly stage within each group of four lanes; lane 0 of a group ends as its sum.
#[inline(always)]
fn butterfly(x: &Row, bit: usize) -> Row {
    core::array::from_fn(|k| {
        if k & bit == 0 {
            x[k] + x[k ^ bit]
        } else {
            x[k ^ bit] - x[k]
        }
    })
}

/// The 4-point transform of each group of four lanes.
#[inline(always)]
fn across(x: &Row) -> Row {
    butterfly(&butterfly(x, 1), 2)
}

/// The 4-point transform down four rows, with the order and signs of `across`.
#[inline(always)]
fn down(x: [Row; 4]) -> [Row; 4] {
    let stage = |x: &[Row; 4], bit: usize| -> [Row; 4] {
        core::array::from_fn(|r| {
            core::array::from_fn(|k| {
                if r & bit == 0 {
                    x[r][k] + x[r ^ bit][k]
                } else {
                    x[r ^ bit][k] - x[r][k]
                }
            })
        })
    };
    stage(&stage(&x, 1), 2)
}

#[inline(always)]
fn magnitudes(x: &Row) -> u32 {
    x.iter().map(|v| u32::from(v.unsigned_abs())).sum()
}

/// The first coefficients of a strip's two 4x4 blocks in row `x`, less `p`.
#[inline(always)]
fn firsts(x: &Row, p: i16) -> u32 {
    u32::from((x[0] - p).unsigned_abs()) + u32::from((x[4] - p).unsigned_abs())
}

/// The least SATD of `src` against its DC prediction `dc` and, where the edges exist, its
/// vertical (from `top`) and horizontal (from `left`) predictions.
pub(super) fn intra_cost(src: &[u8; B * B], dc: u8, top: Option<&[u8; B]>, left: Option<&[u8; B]>) -> u32 {
    let above = top.map(|t| across(&t.map(i16::from)).map(|v| 4 * v));
    let beside = left.map(|l| across(&l.map(i16::from)).map(|v| 4 * v));
    let (mut c_dc, mut c_v, mut c_h) = (0, 0, 0);
    for y in [0, 4] {
        let w = down(core::array::from_fn(|r| {
            across(&core::array::from_fn(|k| i16::from(src[B * (y + r) + k])))
        }));
        let all: u32 = w.iter().map(magnitudes).sum();
        c_dc += all - firsts(&w[0], 0) + firsts(&w[0], 16 * i16::from(dc));
        if let Some(p) = &above {
            c_v += all - magnitudes(&w[0]) + magnitudes(&core::array::from_fn(|k| w[0][k] - p[k]));
        }
        if let Some(p) = &beside {
            for (row, &q) in w.iter().zip(&p[y..y + 4]) {
                c_h += firsts(row, q);
            }
            c_h += all - w.iter().map(|row| firsts(row, 0)).sum::<u32>();
        }
    }
    let mut best = c_dc;
    if above.is_some() {
        best = best.min(c_v);
    }
    if beside.is_some() {
        best = best.min(c_h);
    }
    best / 2
}
