//! Motion search for the partitions of one macroblock: per partition the predicted vector
//! (8.4.1.3), an integer search seeded with it and the neighbours' vectors (the descent
//! centred on the best of them), then sub-sample refinement. Costs are SATD plus lambda times the bits of mvd_l0 and ref_idx_l0.

use super::decision::InterPred;
use crate::frame::RefPicture;
use crate::inter::mvpred::{MotionNb, predict};
use crate::inter::search::{Block, Search, Window, mvd_bits};
use crate::inter::weight::PredWeights;
use crate::inter::{Area, BlockMotion, Mv, MvLimits, PartRect, Partition};
use crate::kernels::Kernels;
use crate::params::{Metric, Motion};

/// The references and knobs of a P picture's analysis.
#[derive(Clone, Copy, Debug)]
pub struct InterParams<'a> {
    /// RefPicList0 as the slices use it (num_ref_idx_l0_active entries).
    pub refs: &'a [&'a RefPicture],
    /// What the motion search reads for each of `refs`: the reference itself, or its
    /// weighted copy (`analysis::weights`) where the slice weights it.
    pub search: &'a [&'a RefPicture],
    /// The slice's explicit weights (P slices; `PredWeights::NONE` elsewhere).
    pub weights: PredWeights,
    pub motion: Motion,
    /// The scroll from the picture to each of `refs` (`scroll`), or empty: a candidate.
    pub scroll: &'a [Mv],
    /// The lookahead's vector of each macroblock from `refs[0]`, or empty: a candidate.
    pub near: &'a [Mv],
    pub limits: MvLimits,
}

/// A searched partitioning and its cost (without the mb_type bits).
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub pred: InterPred,
    pub cost: u32,
}

/// Bits of ref_idx_l0 = `idx` coded te(v) with `count` active references (9.1).
pub fn ref_bits(idx: usize, count: usize) -> u32 {
    match count {
        1 => 0,
        2 => 1,
        _ => 2 * (idx as u32 + 1).ilog2() + 1,
    }
}

/// The searches of one macroblock at luma (x0, y0).
#[derive(Clone, Copy, Debug)]
pub struct MbSearch<'a> {
    pub src: &'a [u8; 256],
    pub x0: isize,
    pub y0: isize,
    /// The macroblock's address.
    pub addr: usize,
    pub nb: &'a MotionNb,
    pub ip: &'a InterParams<'a>,
    pub lambda: u32,
    /// How the costs returned are measured, whatever the refinement compared by.
    pub metric: Metric,
    pub k: &'a Kernels,
}

/// The vector one partition's search found.
struct Found {
    mv: Mv,
    mvp: Mv,
    cost: u32,
    /// The cost of the whole-sample vector the refinement started from.
    whole: u32,
}

/// The most a whole-sample cost may be for its refinement to pay beside another reference's,
/// the least so far: half more.
fn near(least: u32) -> u32 {
    least.saturating_add(least / 2)
}

/// Notes in `cur`, by 4x4 block, the motion of the partition over `r` (4x4 units).
pub(super) fn place(cur: &mut [BlockMotion; 16], r: &PartRect, m: BlockMotion) {
    for by in r.y..r.y + r.h {
        cur[4 * by + r.x..4 * by + r.x + r.w].fill(m);
    }
}

impl MbSearch<'_> {
    /// The search of the rectangle `r` (4x4 units) in reference `ref_idx`, around `mvp` as far
    /// as vectors may point.
    pub(super) fn of(&self, r: &PartRect, ref_idx: usize, mvp: Mv) -> Search<'_> {
        let pic = self.ip.search[ref_idx];
        let block = Block {
            src: &self.src[4 * r.y * 16 + 4 * r.x..],
            stride: 16,
            area: Area {
                x: self.x0 + 4 * r.x as isize,
                y: self.y0 + 4 * r.y as isize,
                w: 4 * r.w,
                h: 4 * r.h,
            },
        };
        Search {
            r: pic,
            block,
            mvp,
            lambda: self.lambda,
            window: Window::bounds(pic, &block, &self.ip.limits),
            k: self.k,
        }
    }

    /// Best vector for the rectangle `r` (4x4 units) into reference `ref_idx`, refined where
    /// the whole-sample one costs at most `most`.
    fn search(
        &self,
        ref_idx: usize,
        part: Partition,
        idx: usize,
        cur: &[BlockMotion; 16],
        seeds: &[Mv],
        most: u32,
    ) -> Found {
        let mvp = predict(self.nb, cur, part, idx, ref_idx as i8);
        let m = &self.ip.motion;
        let mut s = self.of(&part.rect(idx), ref_idx, mvp);
        let mut cands = [Mv::ZERO; 9];
        let mut n = 0;
        let nbs = [self.nb.left[0], self.nb.top[0], self.nb.top_right, self.nb.top_left];
        for mv in seeds
            .iter()
            .chain(self.ip.scroll.get(ref_idx))
            .chain(self.ip.near.get(self.addr).filter(|_| ref_idx == 0))
            .copied()
            .chain(nbs.into_iter().flatten().filter(|b| b.ref_idx >= 0).map(|b| b.mv))
        {
            if n < cands.len() && mv != mvp && !cands[..n].contains(&mv) {
                cands[n] = mv;
                n += 1;
            }
        }
        // Candidates anywhere in the bounds (large motion leaves the median behind); the
        // descent and the refinement stay within the range around the best of them.
        let start = s.start(&cands[..n]);
        s.window = Window::around(s.window, start.0, m.range);
        let mut best = s.descend_from(start, m.method);
        if m.subpel_metric != Metric::Sad {
            best.1 = s.subpel_cost(best.0, m.subpel_metric);
        }
        let (mv, refined) = if best.1 > most {
            best
        } else {
            s.refine(best, m.subpel, m.subpel_ring, m.subpel_metric)
        };
        let cost = if m.subpel_metric == self.metric {
            refined
        } else {
            s.subpel_cost(mv, self.metric)
        };
        let rate = self.lambda * ref_bits(ref_idx, self.ip.refs.len());
        Found {
            mv,
            mvp,
            cost: cost + rate,
            whole: best.1,
        }
    }

    /// Searches `part` with every partition into `ref_idx`, in mbPartIdx order.
    pub fn partitioned(&self, part: Partition, ref_idx: usize, seed: Mv) -> Candidate {
        let mut cur = [BlockMotion::INTRA; 16];
        let mut pred = InterPred {
            part,
            ref_idx: [ref_idx as u8; 4],
            mv: [Mv::ZERO; 4],
            mvd: [Mv::ZERO; 4],
        };
        let mut cost = 0;
        for idx in 0..part.count() {
            let found = self.search(ref_idx, part, idx, &cur, &[seed, Mv::ZERO], u32::MAX);
            let mv = found.mv;
            pred.mv[idx] = mv;
            pred.mvd[idx] = mv - found.mvp;
            cost += found.cost;
            let ref_idx = ref_idx as i8;
            place(&mut cur, &part.rect(idx), BlockMotion { ref_idx, mv });
        }
        Candidate { pred, cost }
    }

    /// The best 16x16 partition over every reference.
    pub fn best_16x16(&self, skip_mv: Mv) -> Candidate {
        self.best_16x16_in(self.ip.refs.len(), skip_mv, u32::MAX)
    }

    /// The best 16x16 partition over the first `count` references, its vectors refined where
    /// their whole-sample ones cost at most `most`.
    pub(super) fn best_16x16_in(&self, count: usize, skip_mv: Mv, most: u32) -> Candidate {
        let (refs, seeds) = (self.ip.refs.len(), [skip_mv, Mv::ZERO]);
        let none = [BlockMotion::INTRA; 16];
        let into = |r: usize, most| self.search(r, Partition::P16x16, 0, &none, &seeds, most);
        let mut best = (0, into(0, most));
        let mut least = best.1.whole;
        for r in 1..refs.min(count) {
            // What a perfect match there would cost: its index and a zero difference.
            if best.1.cost <= self.lambda * (ref_bits(r, refs) + mvd_bits(Mv::ZERO, Mv::ZERO)) {
                break;
            }
            let found = into(r, most.min(near(least)));
            least = least.min(found.whole);
            if found.cost < best.1.cost {
                best = (r, found);
            }
        }
        let (r, Found { mv, mvp, cost, .. }) = best;
        let pred = InterPred {
            part: Partition::P16x16,
            ref_idx: [r as u8; 4],
            mv: [mv, Mv::ZERO, Mv::ZERO, Mv::ZERO],
            mvd: [mv - mvp, Mv::ZERO, Mv::ZERO, Mv::ZERO],
        };
        Candidate { pred, cost }
    }
}
