//! Sub-sample refinement: from the best whole-sample vector, the half-sample neighbours, then
//! the quarter-sample neighbours (all eight, or the four of the cross), scored by the
//! distortion (SATD or SAD) of the interpolated prediction plus lambda times the vector
//! difference's bits.

use super::Mv;
use super::interp::{luma_source, predict_luma, tap_rows};
use super::search::{Search, mvd_bits};
use crate::params::{Metric, SubpelRing};

const SQUARE: [(i16, i16); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
const CROSS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];

impl Search<'_> {
    /// The distortion by `metric` of the prediction with vector `mv`, plus its rate. A
    /// prediction that is one plane's samples is read where it lies; only an average of two
    /// planes is built.
    pub fn subpel_cost(&self, mv: Mv, metric: Metric) -> u32 {
        let (b, a) = (&self.block, self.block.area);
        let distortion = match luma_source(self.r, a, mv) {
            (xi, yi, (tap, None)) => {
                let pred = tap_rows(self.r, xi, yi, tap);
                self.k
                    .distortion(metric, b.src, b.stride, pred, self.r.luma.stride(), a.w, a.h)
            }
            _ => {
                let mut pred = [0u8; 256];
                predict_luma(self.r, a, mv, &mut pred, 16, self.k);
                self.k.distortion(metric, b.src, b.stride, &pred, 16, a.w, a.h)
            }
        };
        distortion + self.lambda * mvd_bits(mv, self.mvp)
    }

    /// `subpel_cost` by SAD of four vectors in the window: in one kernel where all are one
    /// plane's samples (half-sample steps from a whole-sample vector) or all averages of two
    /// (quarter-sample steps from a half-sample one).
    fn subpel_sad4(&self, mv: [Mv; 4]) -> [u32; 4] {
        let (b, a) = (&self.block, self.block.area);
        let at = mv.map(|m| luma_source(self.r, a, m));
        let rows = |i: usize, t| tap_rows(self.r, at[i].0, at[i].1, t);
        let stride = self.r.luma.stride();
        let sads = match at.map(|(_, _, taps)| taps) {
            [(p0, None), (p1, None), (p2, None), (p3, None)] => {
                let refs = [rows(0, p0), rows(1, p1), rows(2, p2), rows(3, p3)];
                self.k.sad_wh_x4(a.w, b.src, b.stride, refs, stride, a.h)
            }
            [(p0, Some(q0)), (p1, Some(q1)), (p2, Some(q2)), (p3, Some(q3))] => {
                let pair = |i, p, q| [rows(i, p), rows(i, q)];
                let refs = [pair(0, p0, q0), pair(1, p1, q1), pair(2, p2, q2), pair(3, p3, q3)];
                self.k.sad_avg_wh_x4(a.w, b.src, b.stride, refs, stride, a.h)
            }
            _ => return mv.map(|m| self.subpel_cost(m, Metric::Sad)),
        };
        core::array::from_fn(|i| sads[i] + self.lambda * mvd_bits(mv[i], self.mvp))
    }

    /// Refines `start` (a whole-sample vector and its `subpel_cost` by `metric`); `level` as `Motion::subpel`, `ring` as
    /// `Motion::subpel_ring`, `metric` as `Motion::subpel_metric`. Returns the best vector and
    /// its `subpel_cost` by `metric`.
    pub fn refine(&self, start: (Mv, u32), level: u8, ring: SubpelRing, metric: Metric) -> (Mv, u32) {
        let ring: &[(i16, i16)] = match ring {
            SubpelRing::Cross => &CROSS,
            SubpelRing::Square => &SQUARE,
        };
        let mut best = start;
        let batched = metric == Metric::Sad && self.block.area.w != 4;
        let rounds = if level >= 3 { 4 } else { 1 };
        for step in [2i16, 1] {
            if (step == 2 && level < 1) || (step == 1 && level < 2) {
                break;
            }
            for _ in 0..rounds {
                let centre = best.0;
                for four in ring.as_chunks::<4>().0 {
                    let cands = four.map(|(dx, dy)| Mv::new(centre.x + dx * step, centre.y + dy * step));
                    let costs = if batched && cands.iter().all(|&c| self.window.contains(c)) {
                        self.subpel_sad4(cands)
                    } else {
                        cands.map(|c| match self.window.contains(c) {
                            true => self.subpel_cost(c, metric),
                            false => u32::MAX,
                        })
                    };
                    for (c, cost) in cands.into_iter().zip(costs) {
                        if cost < best.1 {
                            best = (c, cost);
                        }
                    }
                }
                if best.0 == centre {
                    break;
                }
            }
        }
        best
    }
}
