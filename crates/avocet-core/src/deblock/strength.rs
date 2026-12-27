//! What the boundary filtering strength bS (8.7.2.1) reads of a macroblock, and its last rule:
//! whether two inter blocks without coefficients use different reference pictures, a different
//! number of vectors, or vectors 4 or more quarter samples apart (for bi-predicted blocks,
//! compared per reference picture). `batch` applies the other rules.

use crate::analysis::MbRecord;
use crate::inter::{BlockMotion, Mv};

/// What bS reads from one macroblock: whether it is intra, which 4x4 luma blocks (bit
/// 4 * by + bx) have coefficients, and the motion of each 8x8 quadrant in raster order. Taken
/// once per macroblock.
///
/// Motion per quadrant is what lets `batch` compare quadrants only: no partition is smaller
/// (`MbRecord::motion`). Sub-8x8 partitions would have to change this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeMb {
    pub intra: bool,
    pub coded: u16,
    pub motion: [BlockMotion; 4],
    /// List-1 motion (B pictures); `None` in other pictures, where no block uses list 1.
    pub motion1: Option<[BlockMotion; 4]>,
}

impl EdgeMb {
    pub fn of(r: &MbRecord) -> EdgeMb {
        EdgeMb {
            intra: r.is_intra(),
            coded: r.coded,
            motion: r.motion.map(|m| m.l0),
            motion1: None,
        }
    }

    /// `of`, with both lists for a macroblock of a B picture (`bi`).
    pub fn of_kind(r: &MbRecord, bi: bool) -> EdgeMb {
        EdgeMb {
            motion1: bi.then(|| r.motion.map(|m| m.l1)),
            ..EdgeMb::of(r)
        }
    }
}

/// One macroblock as bS reads it: its `EdgeMb`, and its slice's RefPicList0 and RefPicList1 as
/// reference picture identities (indexed by refIdxLX).
#[derive(Clone, Copy, Debug)]
pub struct MbSide<'a> {
    pub mb: &'a EdgeMb,
    pub refs: &'a [u32],
    pub refs1: &'a [u32],
}

/// The last rule of bS between quadrant `i` of `p` and quadrant `j` of `q`, both inter.
pub(super) fn differs(p: &MbSide, i: usize, q: &MbSide, j: usize) -> bool {
    if p.mb.motion1.is_some() || q.mb.motion1.is_some() {
        return bi_differs(&vectors(p, i), &vectors(q, j));
    }
    let (mp, mq) = (p.mb.motion[i], q.mb.motion[j]);
    let pic = |s: &MbSide, r: i8| s.refs[usize::try_from(r).expect("inter blocks have a reference")];
    far(mp.mv, mq.mv) || pic(p, mp.ref_idx) != pic(q, mq.ref_idx)
}

/// Vectors 4 or more quarter samples apart in either component.
fn far(a: Mv, b: Mv) -> bool {
    (i32::from(a.x) - i32::from(b.x)).abs() >= 4 || (i32::from(a.y) - i32::from(b.y)).abs() >= 4
}

/// The (reference picture, vector) pairs quadrant `k` predicts from: one or two.
fn vectors(s: &MbSide, k: usize) -> ([(u32, Mv); 2], usize) {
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
