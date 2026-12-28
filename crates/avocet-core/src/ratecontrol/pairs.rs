//! What a frame costs when it is predicted from frames further away than its neighbour, from
//! one side or from both, on the half-resolution pictures: the estimates that choose how many
//! B pictures go between two anchors (`encoder::minigop`). Costs are sums over the blocks of
//! 8x8 SATD, at most the block's intra cost. Nothing here is normative.

use super::lowres::{B, LowRes, RANGE, search};
use crate::kernels::Kernels;
use alloc::vec::Vec;

type Vector = (i32, i32);

/// The rate of a vector other than the left neighbour's, in SATD units.
const VECTOR_COST: u32 = 4;

/// A frame's half-resolution picture and its blocks' intra costs.
#[derive(Clone, Debug)]
pub struct Look {
    low: LowRes,
    intra: Vec<u32>,
}

/// A frame predicted from another: the vector of each block, and the whole cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    vectors: Vec<Vector>,
    pub cost: u64,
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

impl Look {
    pub fn new(low: LowRes, k: &Kernels) -> Look {
        let intra = low.positions().map(|(x, y)| low.intra_cost(x, y, &low.block(x, y), k));
        Look {
            intra: intra.collect(),
            low,
        }
    }

    /// Predicts the frame from `from`, `distance` frames away in either direction. Each block's
    /// search starts from its neighbours' vectors, within `RANGE` samples per frame.
    pub fn predict_from(&self, from: &Look, distance: usize, k: &Kernels) -> Field {
        let across = self.low.blocks().0;
        let mut vectors: Vec<Vector> = Vec::with_capacity(self.intra.len());
        let mut cost = 0;
        for (at, (x, y)) in self.low.positions().enumerate() {
            let left = if x > 0 { vectors[at - 1] } else { (0, 0) };
            let top = if y > 0 { vectors[at - across] } else { (0, 0) };
            let (range, src) = (RANGE * distance as i32, self.low.block(x, y));
            let (satd, v) = search(&from.low, (x, y), &src, &[(0, 0), left, top], range, k);
            let rate = if v == left { 0 } else { VECTOR_COST };
            cost += u64::from((satd + rate).min(self.intra[at]));
            vectors.push(v);
        }
        Field { vectors, cost }
    }

    /// The cost of the frame between two others, each block predicted from the better of them or
    /// from the average of both, with the vectors `predict_from` found into each.
    pub fn between(&self, sides: [(&Look, &Field); 2], k: &Kernels) -> u64 {
        let block = |(at, (x, y)): (usize, (usize, usize))| {
            let src = self.low.block(x, y);
            let [a, b] = sides.map(|(from, f)| from.low.block_moved(x, y, f.vectors[at]));
            let both = core::array::from_fn(|i| (u16::from(a[i]) + u16::from(b[i])).div_ceil(2) as u8);
            [a, b, both]
                .iter()
                .map(|p| k.satd(&src, B, p, B, B, B))
                .fold(self.intra[at], u32::min)
        };
        self.low.positions().enumerate().map(block).map(u64::from).sum()
    }
}
