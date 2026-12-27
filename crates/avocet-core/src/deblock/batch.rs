//! bS of every edge of a macroblock at once (8.7.2.1), from the macroblock's `EdgeMb` and
//! those of its left and upper neighbours: intra as a constant, coded blocks as one 16-bit
//! mask per direction, and motion compared per 8x8 quadrant. Tested against the rules applied
//! to each pair of 4x4 blocks (`tests/deblock_batch.rs`).
//!
//! The motion of a quadrant's four blocks is one (`EdgeMb`), so it differs only across the
//! macroblock's edge and its middle; the edges at 4 and 12 samples get bS from coefficients
//! alone.

use super::strength::{MbSide, differs};

/// `bs[0][e][k]`: vertical edge e (luma column 4e), segment k (rows 4k..4k + 4);
/// `bs[1][e][k]`: horizontal edge e (row 4e), segment k (columns 4k..4k + 4).
pub type MbBs = [[[u8; 4]; 4]; 2];

/// bS of the macroblock `cur`; `left` and `top` are the neighbours whose shared edge is
/// filtered (`None`: edge 0 of that direction is not filtered and its bS are 0).
pub fn mb_bs(cur: &MbSide, left: Option<&MbSide>, top: Option<&MbSide>) -> MbBs {
    [direction(cur, left, true), direction(cur, top, false)]
}

/// A 4x4 mask of blocks in raster order, transposed.
fn transpose(m: u16) -> u16 {
    let t = (m ^ (m >> 3)) & 0x0A0A;
    let m = m ^ t ^ (t << 3);
    let t = (m ^ (m >> 6)) & 0x00CC;
    m ^ t ^ (t << 6)
}

/// The low four bits of `m` as four bytes, 0 or 1, bit k in byte k.
fn spread(m: u16) -> u32 {
    (u32::from(m & 0xF) * 0x0020_4081) & 0x0101_0101
}

/// Masks here have bit 4 * e + k for segment k of edge e.
fn direction(cur: &MbSide, nb: Option<&MbSide>, vertical: bool) -> [[u8; 4]; 4] {
    let edge0 = |v: u8| if nb.is_some() { [v; 4] } else { [0; 4] };
    if cur.mb.intra {
        return [edge0(4), [3; 4], [3; 4], [3; 4]];
    }
    let along = |m: u16| if vertical { transpose(m) } else { m };
    let own = along(cur.mb.coded);
    // The p blocks' coded bits, at their q blocks' positions.
    let coded = own | (own << 4) | nb.map_or(0, |n| along(n.mb.coded) >> 12);
    let moved = moved(cur, nb, vertical);
    let mut out: [[u8; 4]; 4] = core::array::from_fn(|e| {
        let (two, one) = (spread(coded >> (4 * e)), spread((moved & !coded) >> (4 * e)));
        (2 * two + one).to_le_bytes()
    });
    match nb {
        None => out[0] = [0; 4],
        Some(n) if n.mb.intra => out[0] = [4; 4],
        Some(_) => {}
    }
    out
}

/// The segments of edges 0 and 2 whose two sides' motion gives bS 1 (`differs`), as if no
/// block were coded. Edge 0 is left out where the neighbour is intra or absent.
fn moved(cur: &MbSide, nb: Option<&MbSide>, vertical: bool) -> u16 {
    // The quadrant in half `h` along the edge, before or after the middle.
    let quadrant = |h: usize, after: usize| if vertical { 2 * h + after } else { 2 * after + h };
    let mut moved = 0;
    for h in 0..2 {
        let (before, after) = (quadrant(h, 0), quadrant(h, 1));
        if differs(cur, before, cur, after) {
            moved |= 0x0300 << (2 * h);
        }
        if let Some(n) = nb.filter(|n| !n.mb.intra)
            && differs(n, after, cur, before)
        {
            moved |= 0x0003 << (2 * h);
        }
    }
    moved
}
