//! What later pictures copy from each macroblock, and the QP it deserves for it.
//!
//! A coding error left in a reference comes back in every picture predicted from it: as an
//! error where the residual is not coded, as bits where it is. Let a block's weight be what its
//! squared error costs the whole stream: its own picture counts it once (scaled as adaptive
//! quantisation scales it), and each block predicted from it counts the share it keeps with that
//! block's own weight. Weights therefore follow the vectors from the last picture in sight back
//! to the first, and equal slopes of rate against weighted error ask for a lower QP by a multiple
//! of the logarithm of the weight.
//!
//! The share a block keeps comes from rate-distortion theory. A residual of variance `c` (what the
//! motion does not explain) over a reference with error `d` is a source of variance `c + d`; at
//! the error `d` its rate changes with the reference's as `d / (c + d)`. Where intra prediction
//! would do as well, nothing is lost with the reference, so the share is scaled by what inter
//! prediction saves on it. Costs and vectors are the half-resolution ones that choose the B
//! pictures (`pairs`). Nothing here is normative; only IEEE-754 basic operations are used, so
//! every target finds the same QPs.

use super::lowres::B;
use super::math::{exp2, log2, round};
use crate::analysis::aq::MAX_OFFSET;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

/// The SATD of an 8x8 block of white noise with standard deviation 1.
const SATD_OF_NOISE: f32 = 102.0;

/// The squared error per sample of a picture coded at QP 25; it doubles every 3 QP.
const ERROR_AT_25: f64 = 8.0;

/// The QP steps per doubling of a block's weight. Theory says 3, for errors that later pictures
/// keep whole; measured on seven clips, 2 is better on most.
const QP_PER_DOUBLING: f64 = 2.0;

/// How a frame predicts from another in the lookahead.
#[derive(Clone, Debug)]
pub struct Parent {
    /// The other's number in output order.
    pub display: u64,
    /// The vector of each block into it, in half-resolution samples.
    pub vectors: Vec<(i32, i32)>,
    /// The share of its error that each block keeps.
    pub shares: Vec<f32>,
}

/// A frame as the propagation sees it.
#[derive(Clone, Debug)]
pub struct Node {
    /// Its number in output order.
    pub display: u64,
    /// Blocks across.
    pub across: usize,
    /// The weight of each block's error in its own picture.
    pub own: Vec<f32>,
    pub parents: Vec<Parent>,
}

/// The squared error per sample expected at nominal QP `qp`.
pub fn expected_error(qp: f64) -> f32 {
    (ERROR_AT_25 * exp2((qp - 25.0) / 3.0)) as f32
}

/// The share of its reference's error that a block of these SATDs keeps, where pictures have
/// the squared error `error` per sample.
pub fn share(intra: u32, inter: u32, error: f32) -> f32 {
    if inter >= intra {
        return 0.0;
    }
    let deviation = inter as f32 / SATD_OF_NOISE;
    (1.0 - inter as f32 / intra as f32) * error / (deviation * deviation + error)
}

/// The weight of a block's error in its own picture, from its QP offset for masking.
pub fn own_weight(offset: i8) -> f32 {
    exp2(-f64::from(offset) / 3.0) as f32
}

/// `own_weight` of each of a picture's blocks.
pub fn own_weights(offsets: &[i8]) -> Vec<f32> {
    let of: [f32; 2 * MAX_OFFSET as usize + 1] = core::array::from_fn(|i| own_weight((i as i32 - MAX_OFFSET) as i8));
    offsets
        .iter()
        .map(|&o| of[(i32::from(o) + MAX_OFFSET) as usize])
        .collect()
}

/// The QP offset of a block that has `offset` for masking, weighs `own` in its own picture and
/// `inherited` in later ones.
pub fn lowered(offset: i8, own: f32, inherited: f32) -> i8 {
    let doublings = log2(1.0 + f64::from(inherited) / f64::from(own));
    let q = round(f64::from(offset) - QP_PER_DOUBLING * doublings);
    q.max(f64::from(-MAX_OFFSET)) as i8
}

impl Parent {
    /// Adds to `sums`, the weights the parent's blocks inherit, what blocks weighing `weights`
    /// take from each: by the area of the parent's block under the moved one.
    fn hand_back(&self, weights: &[f32], across: usize, sums: &mut [f32]) {
        let rows = weights.chunks_exact(across).zip(self.vectors.chunks_exact(across));
        for (by, ((weights, vectors), shares)) in rows.zip(self.shares.chunks_exact(across)).enumerate() {
            for (bx, ((&weight, &(dx, dy)), &share)) in weights.iter().zip(vectors).zip(shares).enumerate() {
                if share == 0.0 {
                    continue;
                }
                let part = weight * share / (B * B) as f32;
                let (x, y) = (((B * bx) as i32 + dx) as usize, ((B * by) as i32 + dy) as usize);
                let (to, right, down) = (y / B * across + x / B, x % B, y % B);
                if right == 0 && down == 0 {
                    sums[to] += part * (B * B) as f32;
                    continue;
                }
                let mut add = |to: usize, area: usize| {
                    if area > 0 {
                        sums[to] += part * area as f32;
                    }
                };
                add(to, (B - right) * (B - down));
                add(to + 1, right * (B - down));
                add(to + across, (B - right) * down);
                add(to + across + 1, right * down);
            }
        }
    }
}

/// The weight each block of the first frame inherits from the others. Frames are in coding
/// order; a parent not among them is behind the first and gets nothing.
pub fn inherited<'a>(frames: impl DoubleEndedIterator<Item = &'a Node>) -> Vec<f32> {
    let mut sums: BTreeMap<u64, Vec<f32>> = BTreeMap::new();
    let mut first = Vec::new();
    for node in frames.rev() {
        let blank = || vec![0.0; node.own.len()];
        first = sums.remove(&node.display).unwrap_or_else(blank);
        let weights: Vec<f32> = first.iter().zip(&node.own).map(|(i, o)| i + o).collect();
        for p in &node.parents {
            let into = sums.entry(p.display).or_insert_with(blank);
            p.hand_back(&weights, node.across, into);
        }
    }
    first
}
