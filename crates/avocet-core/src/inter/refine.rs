//! Sub-sample refinement: from the best whole-sample vector, the half-sample neighbours, then
//! the quarter-sample neighbours (all eight, or the four of the cross), scored by the
//! distortion (SATD or SAD) of the interpolated prediction plus lambda times the vector
//! difference's bits.

use super::Mv;
use super::interp::{luma_source, tap_rows};
use super::search::{Search, mvd_bits};
use crate::params::{Metric, SubpelRing};

const SQUARE: [(i16, i16); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
const CROSS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
/// The rows of a block scored before the cost so far is compared with the best one's.
const CUT: usize = 8;

/// Whether the ring of `step` around `centre`, or the centre itself, holds `mv`.
fn around(ring: SubpelRing, centre: Mv, step: i16, mv: Mv) -> bool {
    let (dx, dy) = ((mv.x - centre.x).abs(), (mv.y - centre.y).abs());
    match ring {
        SubpelRing::Cross => dx + dy <= step,
        SubpelRing::Square => dx.max(dy) <= step,
    }
}

impl Search<'_> {
    /// The distortion by `metric` of the prediction with vector `mv`, plus its rate.
    pub fn subpel_cost(&self, mv: Mv, metric: Metric) -> u32 {
        self.subpel_below(mv, metric, u32::MAX).unwrap_or(u32::MAX)
    }

    /// `subpel_cost` where it is below `limit`: the rows left are not read once it is not. A
    /// prediction that is one plane's samples is read where it lies; only an average of two
    /// planes is built.
    #[inline]
    fn subpel_below(&self, mv: Mv, metric: Metric, limit: u32) -> Option<u32> {
        let (b, a) = (&self.block, self.block.area);
        let mut cost = self.lambda * mvd_bits(mv, self.mvp);
        if cost >= limit {
            return None;
        }
        let (xi, yi, (tap, other)) = luma_source(self.r, a, mv);
        let stride = self.r.luma.stride();
        let rows = |t| tap_rows(self.r, xi, yi, t);
        let (whole, other) = (rows(tap), other.map(rows));
        let mut pred = [0u8; 16 * CUT];
        for y in (0..a.h).step_by(CUT) {
            let h = CUT.min(a.h - y);
            let at = y * stride;
            let (p, s) = match other {
                None => (&whole[at..], stride),
                Some(other) => {
                    self.k
                        .avg2(&mut pred, 16, &whole[at..], stride, &other[at..], stride, a.w, h);
                    (&pred[..], 16)
                }
            };
            cost += self
                .k
                .distortion(metric, &b.src[y * b.stride..], b.stride, p, s, a.w, h);
            if cost >= limit {
                return None;
            }
        }
        Some(cost)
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
        let offsets: &[(i16, i16)] = match ring {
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
            // The last centre: what lay around it did not cost less than what was chosen there.
            let mut left = None;
            for _ in 0..rounds {
                let centre = best.0;
                for four in offsets.as_chunks::<4>().0 {
                    let cands = four.map(|(dx, dy)| Mv::new(centre.x + dx * step, centre.y + dy * step));
                    if !(batched && cands.iter().all(|&c| self.window.contains(c))) {
                        for c in cands {
                            let known = left.is_some_and(|l| around(ring, l, step, c));
                            if !known && self.window.contains(c) {
                                best = self.subpel_below(c, metric, best.1).map_or(best, |cost| (c, cost));
                            }
                        }
                        continue;
                    }
                    let costs = self.subpel_sad4(cands);
                    for (c, cost) in cands.into_iter().zip(costs) {
                        if cost < best.1 {
                            best = (c, cost);
                        }
                    }
                }
                if best.0 == centre {
                    break;
                }
                left = Some(centre);
            }
        }
        best
    }
}
