//! Boundary filtering strength bS (8.7.2.1) for frame macroblocks without SP/SI slices: 4 on a
//! macroblock edge touching an intra macroblock and 3 inside one; otherwise 2 when either 4x4
//! luma block has coded coefficients; otherwise 1 when the two blocks use different reference
//! pictures, a different number of vectors, or vectors 4 or more quarter samples apart (for
//! bi-predicted blocks, compared per reference picture); otherwise 0.

use crate::analysis::decision::MbDecision;
use crate::inter::{BlockMotion, Mv};
use crate::intra::modes::block_at;

/// bS for an edge with an intra macroblock on at least one side.
pub const fn intra(mb_edge: bool) -> u8 {
    if mb_edge { 4 } else { 3 }
}

/// What bS reads from one macroblock: whether it is intra, which 4x4 luma blocks (bit
/// 4 * by + bx) have coefficients, and each block's motion. Taken once per macroblock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeMb {
    pub intra: bool,
    pub coded: u16,
    pub motion: [BlockMotion; 16],
    /// List-1 motion (B pictures); `None` in other pictures, where no block uses list 1.
    pub motion1: Option<[BlockMotion; 16]>,
}

impl EdgeMb {
    pub fn of(d: &MbDecision) -> EdgeMb {
        let coded = (0..16).fold(0u16, |m, i| {
            m | (u16::from(d.luma_total_coeff(block_at(i % 4, i / 4)) > 0) << i)
        });
        EdgeMb {
            intra: d.is_intra(),
            coded,
            motion: core::array::from_fn(|i| d.block_motion(i % 4, i / 4)),
            motion1: None,
        }
    }

    /// `of`, with both lists for a macroblock of a B picture (`bi`).
    pub fn of_kind(d: &MbDecision, bi: bool) -> EdgeMb {
        let e = EdgeMb::of(d);
        if !bi {
            return e;
        }
        EdgeMb {
            motion: core::array::from_fn(|i| d.bi_motion(i % 4, i / 4).l0),
            motion1: Some(core::array::from_fn(|i| d.bi_motion(i % 4, i / 4).l1)),
            ..e
        }
    }
}

/// One side of an edge: the macroblock, the 4x4 block (column, row) holding p0 or q0, and the
/// slice's RefPicList0 and RefPicList1 as reference picture identities (indexed by refIdxLX).
#[derive(Clone, Copy, Debug)]
pub struct Side<'a> {
    pub mb: &'a EdgeMb,
    pub blk: (usize, usize),
    pub refs: &'a [u32],
    pub refs1: &'a [u32],
}

/// bS of the edge between `p` and `q`.
pub fn bs(p: &Side, q: &Side, mb_edge: bool) -> u8 {
    if p.mb.intra || q.mb.intra {
        return intra(mb_edge);
    }
    let raster = |s: &Side| 4 * s.blk.1 + s.blk.0;
    let coded = |s: &Side| s.mb.coded & (1 << raster(s)) != 0;
    if coded(p) || coded(q) {
        return 2;
    }
    if p.mb.motion1.is_some() || q.mb.motion1.is_some() {
        return u8::from(bi_differs(&vectors(p), &vectors(q)));
    }
    let (mp, mq) = (p.mb.motion[raster(p)], q.mb.motion[raster(q)]);
    let pic = |s: &Side, r: i8| s.refs[usize::try_from(r).expect("inter blocks have a reference")];
    if pic(p, mp.ref_idx) != pic(q, mq.ref_idx) || far(mp.mv, mq.mv) {
        1
    } else {
        0
    }
}

/// Vectors 4 or more quarter samples apart in either component.
fn far(a: Mv, b: Mv) -> bool {
    (i32::from(a.x) - i32::from(b.x)).abs() >= 4 || (i32::from(a.y) - i32::from(b.y)).abs() >= 4
}

/// The (reference picture, vector) pairs a block predicts from: one or two.
fn vectors(s: &Side) -> ([(u32, Mv); 2], usize) {
    let k = 4 * s.blk.1 + s.blk.0;
    let lists = [
        (s.mb.motion[k], s.refs),
        (s.mb.motion1.map_or(BlockMotion::INTRA, |m| m[k]), s.refs1),
    ];
    let mut out = [(0, Mv::ZERO); 2];
    let mut n = 0;
    for (m, refs) in lists {
        if let Ok(r) = usize::try_from(m.ref_idx) {
            out[n] = (refs[r], m.mv);
            n += 1;
        }
    }
    assert!(n > 0, "an inter block predicts from a list");
    (out, n)
}

/// The bS = 1 conditions of 8.7.2.1 between two inter blocks of frame macroblocks: other
/// reference pictures or another number of vectors; one vector each, far apart; two vectors
/// for two different pictures, far apart for either picture; two vectors for one picture
/// on both sides, far apart in both the straight and the crossed pairing.
fn bi_differs(p: &([(u32, Mv); 2], usize), q: &([(u32, Mv); 2], usize)) -> bool {
    let ((pv, pn), (qv, qn)) = (p, q);
    if pn != qn {
        return true;
    }
    if *pn == 1 {
        return pv[0].0 != qv[0].0 || far(pv[0].1, qv[0].1);
    }
    let same_pics = |a: [(u32, Mv); 2], b: [(u32, Mv); 2]| {
        (a[0].0 == b[0].0 && a[1].0 == b[1].0) || (a[0].0 == b[1].0 && a[1].0 == b[0].0)
    };
    if !same_pics(*pv, *qv) {
        return true;
    }
    if pv[0].0 != pv[1].0 {
        // Two different pictures: compare the vectors that refer to the same picture.
        let q_for = |pic: u32| if qv[0].0 == pic { qv[0].1 } else { qv[1].1 };
        return far(pv[0].1, q_for(pv[0].0)) || far(pv[1].1, q_for(pv[1].0));
    }
    let straight = far(pv[0].1, qv[0].1) || far(pv[1].1, qv[1].1);
    let crossed = far(pv[0].1, qv[1].1) || far(pv[1].1, qv[0].1);
    straight && crossed
}
