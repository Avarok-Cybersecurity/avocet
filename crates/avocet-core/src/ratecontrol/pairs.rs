//! What a frame costs when it is predicted from frames further away than its neighbour, from
//! one side or from both, on the half-resolution pictures: the estimates that choose how many
//! B pictures go between two anchors (`encoder::minigop`). Costs are sums over the blocks of
//! 8x8 SATD, at most the block's intra cost. Nothing here is normative.

use super::lowres::{B, LowRes, search};
use crate::inter::Mv;
use crate::kernels::Kernels;
use alloc::sync::Arc;
use alloc::vec::Vec;

type Vector = (i32, i32);

/// How far a frame's search goes per frame of distance, in half-resolution samples.
const REACH: i32 = 64;

/// The rate of a vector other than the left neighbour's, in SATD units.
const VECTOR_COST: u32 = 4;

/// How many halvings below the half-resolution picture the search starts.
const COARSE: usize = 3;

/// A frame's half-resolution picture and its blocks' intra costs.
#[derive(Clone, Debug)]
pub struct Look {
    low: Arc<LowRes>,
    /// `low` halved again and again, the smallest last: fast motion is found there first.
    coarse: Vec<LowRes>,
    intra: Vec<u32>,
}

/// A frame predicted from another: the vector of each block, and the whole cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub vectors: Vec<Vector>,
    /// Each block's cost, at most its intra cost, without its vector's.
    pub costs: Vec<u32>,
    pub cost: u64,
}

/// A frame predicted from two others: each block's cost, and how many halves of it come from
/// the second one.
#[derive(Clone, Debug)]
pub struct Blend {
    pub costs: Vec<u32>,
    pub second: Vec<u8>,
}

impl Blend {
    pub fn cost(&self) -> u64 {
        self.costs.iter().copied().map(u64::from).sum()
    }
}

impl LowRes {
    /// The upper-left samples of the blocks, row by row.
    fn positions(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (across, down) = self.blocks();
        (0..across * down).map(move |i| (B * (i % across), B * (i / across)))
    }

    /// The block at (x0, y0) moved by `v`, which a search found.
    fn block_moved(&self, x0: usize, y0: usize, v: (i32, i32)) -> [u8; B * B] {
        self.block((x0 as i32 + v.0) as usize, (y0 as i32 + v.1) as usize)
    }
}

impl Field {
    /// The vectors in quarter samples of the full-resolution picture.
    pub fn full_resolution(&self) -> impl Iterator<Item = Mv> + use<'_> {
        self.vectors
            .iter()
            .map(|&(x, y)| Mv::new((8 * x) as i16, (8 * y) as i16))
    }
}

impl Look {
    pub fn new(low: Arc<LowRes>, k: &Kernels) -> Look {
        let intra = low.positions().map(|(x, y)| low.intra_cost(x, y, &low.block(x, y), k));
        Look {
            intra: intra.collect(),
            coarse: core::iter::successors(low.halved(k), |l| l.halved(k))
                .take(COARSE)
                .collect(),
            low,
        }
    }

    /// The blocks' costs without prediction from others.
    pub fn intra(&self) -> &[u32] {
        &self.intra
    }

    /// The cost of the frame without prediction from others.
    pub fn intra_total(&self) -> u64 {
        self.intra.iter().copied().map(u64::from).sum()
    }

    /// Predicts the frame from `from`, `distance` frames away in either direction: the vectors
    /// of each halved picture, from the smallest up, start the search in the next.
    pub fn predict_from(&self, from: &Look, distance: usize, k: &Kernels) -> Field {
        let range = REACH * distance as i32;
        let mut parents: Option<(usize, Vec<Vector>)> = None;
        for (level, (cur, prev)) in self.coarse.iter().zip(&from.coarse).enumerate().rev() {
            let found = field(cur, prev, parents.as_ref(), range >> (level + 1), k, |_, _, _| {});
            parents = Some((cur.blocks().0, found));
        }
        let mut cost = 0;
        let mut costs = Vec::with_capacity(self.intra.len());
        let vectors = field(&self.low, &from.low, parents.as_ref(), range, k, |at, satd, v_left| {
            let rate = if v_left { 0 } else { VECTOR_COST };
            cost += u64::from((satd + rate).min(self.intra[at]));
            costs.push(satd.min(self.intra[at]));
        });
        Field { vectors, costs, cost }
    }

    /// The frame between two others, each block predicted from the better of them or
    /// from the average of both, with the vectors `predict_from` found into each.
    pub fn between(&self, sides: [(&Look, &Field); 2], k: &Kernels) -> Blend {
        let block = |(at, (x, y)): (usize, (usize, usize))| {
            let src = self.low.block(x, y);
            let [a, b] = sides.map(|(from, f)| from.low.block_moved(x, y, f.vectors[at]));
            let both: [u8; B * B] = core::array::from_fn(|i| (u16::from(a[i]) + u16::from(b[i])).div_ceil(2) as u8);
            let both = k.satd(&src, B, &both, B, B, B);
            let [a, b] = sides.map(|(_, f)| f.costs[at]);
            let (cost, second) = [(b, 2), (both, 1)]
                .into_iter()
                .fold((a, 0), |m, c| if c.0 < m.0 { c } else { m });
            (cost.min(self.intra[at]), second)
        };
        let (costs, second) = self.low.positions().enumerate().map(block).unzip();
        Blend { costs, second }
    }
}

/// The vector of each block of `cur` from `prev`, its search started from its neighbours' and
/// from its parent's, the block over it in the picture half the size (`parents`: blocks across, and
/// their vectors). `each` learns a block's index, its SATD and whether its vector is the left one's.
fn field(
    cur: &LowRes,
    prev: &LowRes,
    parents: Option<&(usize, Vec<Vector>)>,
    range: i32,
    k: &Kernels,
    mut each: impl FnMut(usize, u32, bool),
) -> Vec<Vector> {
    let across = cur.blocks().0;
    let mut vectors: Vec<Vector> = Vec::with_capacity(across * cur.blocks().1);
    for (at, (x, y)) in cur.positions().enumerate() {
        let left = if x > 0 { vectors[at - 1] } else { (0, 0) };
        let top = if y > 0 { vectors[at - across] } else { (0, 0) };
        let parent = parents.map_or((0, 0), |(wide, v)| {
            let tall = v.len() / wide;
            let (px, py) = ((x / B / 2).min(wide - 1), (y / B / 2).min(tall - 1));
            let (dx, dy) = v[wide * py + px];
            (2 * dx, 2 * dy)
        });
        let (satd, v) = search(prev, (x, y), &cur.block(x, y), &[(0, 0), left, top, parent], range, k);
        each(at, satd, v == left);
        vectors.push(v);
    }
    vectors
}
