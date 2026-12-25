//! bS of every edge of a macroblock at once (8.7.2.1), from the macroblock's `EdgeMb` and
//! those of its left and upper neighbours: intra as a constant, coded blocks as one 16-bit
//! mask per direction, and for macroblocks predicting from one list the reference pictures
//! and vectors of the 16 block pairs compared together. Blocks of B macroblocks that are
//! neither intra nor coded take `strength::bs`, which is also the reference this is tested
//! against (`tests/deblock_batch.rs`).

use super::strength::{self, EdgeMb, Side};
use crate::inter::BlockMotion;

/// One macroblock as bS reads it: its `EdgeMb` and its slice's lists as picture identities.
#[derive(Clone, Copy, Debug)]
pub struct MbSide<'a> {
    pub mb: &'a EdgeMb,
    pub refs: &'a [u32],
    pub refs1: &'a [u32],
}

/// `bs[0][e][k]`: vertical edge e (luma column 4e), segment k (rows 4k..4k + 4);
/// `bs[1][e][k]`: horizontal edge e (row 4e), segment k (columns 4k..4k + 4).
pub type MbBs = [[[u8; 4]; 4]; 2];

/// bS of the macroblock `cur`; `left` and `top` are the neighbours whose shared edge is
/// filtered (`None`: edge 0 of that direction is not filtered and its bS are 0).
pub fn mb_bs(cur: &MbSide, left: Option<&MbSide>, top: Option<&MbSide>) -> MbBs {
    [direction(cur, left, true), direction(cur, top, false)]
}

/// Raster index of the q block of edge `e`, segment `k`.
fn q_block(vertical: bool, e: usize, k: usize) -> usize {
    if vertical { 4 * k + e } else { 4 * e + k }
}

/// The p block of q block `i`: in `cur` one block left (up), or in the neighbour.
fn p_block(vertical: bool, i: usize) -> (bool, usize) {
    match (vertical, i % 4, i / 4) {
        (true, 0, _) => (true, i + 3),
        (true, ..) => (false, i - 1),
        (false, _, 0) => (true, i + 12),
        (false, ..) => (false, i - 4),
    }
}

fn direction(cur: &MbSide, nb: Option<&MbSide>, vertical: bool) -> [[u8; 4]; 4] {
    let edge0 = |v: u8| if nb.is_some() { [v; 4] } else { [0; 4] };
    if cur.mb.intra {
        return [edge0(4), [3; 4], [3; 4], [3; 4]];
    }
    // The p blocks' coded bits, at their q blocks' positions.
    let (inner, outer) = if vertical {
        (
            (cur.mb.coded << 1) & !0x1111,
            nb.map_or(0, |n| (n.mb.coded >> 3) & 0x1111),
        )
    } else {
        (cur.mb.coded << 4, nb.map_or(0, |n| n.mb.coded >> 12))
    };
    let coded = cur.mb.coded | inner | outer;
    let moved = if cur.mb.motion1.is_none() && nb.is_none_or(|n| n.mb.motion1.is_none()) {
        one_list(cur, nb, vertical, coded)
    } else {
        two_lists(cur, nb, vertical, coded)
    };
    let mut out: [[u8; 4]; 4] = core::array::from_fn(|e| {
        core::array::from_fn(|k| {
            let i = q_block(vertical, e, k);
            if coded >> i & 1 == 1 { 2 } else { (moved >> i & 1) as u8 }
        })
    });
    match nb {
        None => out[0] = [0; 4],
        Some(n) if n.mb.intra => out[0] = [4; 4],
        Some(_) => {}
    }
    out
}

/// Bit i: q block i and its p block use different reference pictures or vectors 4 or
/// more quarter samples apart (one list on both sides). Blocks in `coded` are not read.
fn one_list(cur: &MbSide, nb: Option<&MbSide>, vertical: bool, coded: u16) -> u16 {
    let key = |s: &MbSide, m: BlockMotion| -> (u32, i32, i32) {
        let r = usize::try_from(m.ref_idx).expect("inter blocks have a reference");
        (s.refs[r], i32::from(m.mv.x), i32::from(m.mv.y))
    };
    let mut moved = 0u16;
    for i in 0..16 {
        let (outside, j) = p_block(vertical, i);
        if coded >> i & 1 == 1 {
            continue;
        }
        let p = match (outside, nb) {
            (true, Some(n)) if !n.mb.intra => key(n, n.mb.motion[j]),
            (true, _) => continue,
            (false, _) => key(cur, cur.mb.motion[j]),
        };
        let q = key(cur, cur.mb.motion[i]);
        let far = (p.1 - q.1).abs() >= 4 || (p.2 - q.2).abs() >= 4;
        moved |= u16::from(p.0 != q.0 || far) << i;
    }
    moved
}

/// `one_list` where a side predicts from two lists: each block pair by `strength::bs`.
fn two_lists(cur: &MbSide, nb: Option<&MbSide>, vertical: bool, coded: u16) -> u16 {
    fn side<'a>(s: &MbSide<'a>, i: usize) -> Side<'a> {
        Side {
            mb: s.mb,
            blk: (i % 4, i / 4),
            refs: s.refs,
            refs1: s.refs1,
        }
    }
    let mut moved = 0u16;
    for i in 0..16 {
        let (outside, j) = p_block(vertical, i);
        let p = match (outside, nb) {
            (true, Some(n)) if !n.mb.intra => side(n, j),
            (true, _) => continue,
            (false, _) => side(cur, j),
        };
        if coded >> i & 1 == 0 {
            moved |= u16::from(strength::bs(&p, &side(cur, i), false) == 1) << i;
        }
    }
    moved
}
