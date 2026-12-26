//! Sub-sample refinement: from the best whole-sample vector, the half-sample neighbours, then
//! the quarter-sample neighbours (all eight, or the four of the cross), scored by the
//! distortion (SATD or SAD) of the interpolated prediction plus lambda times the vector
//! difference's bits.

use super::Mv;
use super::interp::{luma_source, predict_luma, tap_rows};
use super::search::{Search, mvd_bits};
use crate::params::SubpelRing;

const SQUARE: [(i16, i16); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
const CROSS: [(i16, i16); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];

impl Search<'_> {
    /// The distortion of the prediction with vector `mv` (by `self.metric`) plus its rate. A prediction that is one plane's
    /// samples is read where it lies; only an average of two planes is built.
    pub fn satd_cost(&self, mv: Mv) -> u32 {
        let (b, a) = (&self.block, self.block.area);
        let satd = match luma_source(self.r, a, mv) {
            (xi, yi, (tap, None)) => {
                let pred = tap_rows(self.r, xi, yi, tap);
                self.k
                    .distortion(self.metric, b.src, b.stride, pred, self.r.luma.stride(), a.w, a.h)
            }
            _ => {
                let mut pred = [0u8; 256];
                predict_luma(self.r, a, mv, &mut pred, 16, self.k);
                self.k.distortion(self.metric, b.src, b.stride, &pred, 16, a.w, a.h)
            }
        };
        satd + self.lambda * mvd_bits(mv, self.mvp)
    }

    /// Refines `start` (a whole-sample vector); `level` as `Motion::subpel`, `ring` as
    /// `Motion::subpel_ring`.
    pub fn refine(&self, start: Mv, level: u8, ring: SubpelRing) -> (Mv, u32) {
        let ring: &[(i16, i16)] = match ring {
            SubpelRing::Cross => &CROSS,
            SubpelRing::Square => &SQUARE,
        };
        let mut best = (start, self.satd_cost(start));
        let rounds = if level >= 3 { 4 } else { 1 };
        for step in [2i16, 1] {
            if (step == 2 && level < 1) || (step == 1 && level < 2) {
                break;
            }
            for _ in 0..rounds {
                let centre = best.0;
                for &(dx, dy) in ring {
                    let c = Mv::new(centre.x + dx * step, centre.y + dy * step);
                    if self.window.contains(c) {
                        let cost = self.satd_cost(c);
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
