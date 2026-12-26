//! Integer-sample motion search: the best of a few predicted candidates, then a diamond or
//! hexagon descent, scored by SAD plus lambda times the bits of the vector difference.

use super::{Area, Mv, MvLimits};
use crate::frame::RefPicture;
use crate::kernels::Kernels;
use crate::params::{Metric, SearchPattern};

/// The block being predicted: source samples (row stride `stride`) and its luma area.
#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    pub src: &'a [u8],
    pub stride: usize,
    pub area: Area,
}

/// The vectors a search may visit, inclusive, in quarter samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub lo: Mv,
    pub hi: Mv,
}

impl Window {
    /// Every vector the block may use: inside the stream's limits and inside the reference's
    /// border.
    pub fn bounds(r: &RefPicture, b: &Block, limits: &MvLimits) -> Window {
        let pad = r.luma.pad() as isize;
        let edge =
            |pos: isize, n: usize, len: usize| (4 * (-pad - pos), 4 * (len as isize + pad - n as isize - 1 - pos));
        let ex = edge(b.area.x, b.area.w, r.luma.width());
        let ey = edge(b.area.y, b.area.h, r.luma.height());
        let meet = |(a, b): (isize, isize), (c, d): (i16, i16)| (a.max(isize::from(c)), b.min(isize::from(d)));
        let ((x0, x1), (y0, y1)) = (meet(ex, limits.x), meet(ey, limits.y));
        Window {
            lo: Mv::new(x0 as i16, y0 as i16),
            hi: Mv::new(x1 as i16, y1 as i16),
        }
    }

    /// `range` samples around `centre`, inside `bounds` (`Window::bounds`); the range is
    /// dropped when it does not meet them.
    pub fn around(bounds: Window, centre: Mv, range: u16) -> Window {
        let q = 4 * range as isize;
        let near = |lo: i16, hi: i16, m: i16| {
            let (a, b) = (
                isize::from(lo).max(isize::from(m) - q),
                isize::from(hi).min(isize::from(m) + q),
            );
            if a <= b { (a as i16, b as i16) } else { (lo, hi) }
        };
        let ((x0, x1), (y0, y1)) = (
            near(bounds.lo.x, bounds.hi.x, centre.x),
            near(bounds.lo.y, bounds.hi.y, centre.y),
        );
        Window {
            lo: Mv::new(x0, y0),
            hi: Mv::new(x1, y1),
        }
    }

    /// `range` samples around `mvp` (`Window::around` of `Window::bounds`).
    pub fn new(r: &RefPicture, b: &Block, mvp: Mv, range: u16, limits: &MvLimits) -> Window {
        Window::around(Window::bounds(r, b, limits), mvp, range)
    }

    pub fn clamp(&self, mv: Mv) -> Mv {
        Mv::new(mv.x.clamp(self.lo.x, self.hi.x), mv.y.clamp(self.lo.y, self.hi.y))
    }

    /// The nearest whole-sample vector inside the window.
    pub fn clamp_integer(&self, mv: Mv) -> Mv {
        let up = |v: i16| (v + 3) & !3;
        let down = |v: i16| v & !3;
        let round = |v: i16, lo: i16, hi: i16| ((v + 2) & !3).clamp(up(lo), down(hi));
        Mv::new(round(mv.x, self.lo.x, self.hi.x), round(mv.y, self.lo.y, self.hi.y))
    }

    pub fn contains(&self, mv: Mv) -> bool {
        (self.lo.x..=self.hi.x).contains(&mv.x) && (self.lo.y..=self.hi.y).contains(&mv.y)
    }
}

/// Bits of se(v) for `v` (9.1, Table 9-3).
pub fn se_bits(v: i32) -> u32 {
    let k = 2 * v.unsigned_abs() - u32::from(v > 0);
    2 * (k + 1).ilog2() + 1
}

/// Bits of a vector difference.
pub fn mvd_bits(mv: Mv, mvp: Mv) -> u32 {
    se_bits(i32::from(mv.x) - i32::from(mvp.x)) + se_bits(i32::from(mv.y) - i32::from(mvp.y))
}

/// A search over one reference: block, predictor, lambda and window.
#[derive(Clone, Copy, Debug)]
pub struct Search<'a> {
    pub r: &'a RefPicture,
    pub block: Block<'a>,
    pub mvp: Mv,
    pub lambda: u32,
    pub window: Window,
    /// How sub-sample refinement measures distortion (the integer search uses SAD).
    pub metric: Metric,
    pub k: &'a Kernels,
}

impl Search<'_> {
    /// SAD at whole-sample vector `mv` plus its rate.
    pub fn sad_cost(&self, mv: Mv) -> u32 {
        let (b, a) = (&self.block, self.block.area);
        let p = &self.r.luma;
        let at = p.offset(a.x + isize::from(mv.x >> 2), a.y + isize::from(mv.y >> 2));
        self.k.sad_wh(a.w, b.src, b.stride, &p.data()[at..], p.stride(), a.h) + self.lambda * mvd_bits(mv, self.mvp)
    }

    /// `sad_cost` of four whole-sample vectors, all inside the window, in one x4 kernel.
    fn sad_cost4(&self, mv: [Mv; 4]) -> [u32; 4] {
        let (b, a) = (&self.block, self.block.area);
        let p = &self.r.luma;
        let refs = mv.map(|m| &p.data()[p.offset(a.x + isize::from(m.x >> 2), a.y + isize::from(m.y >> 2))..]);
        let sads = self.k.sad_wh_x4(a.w, b.src, b.stride, refs, p.stride(), a.h);
        core::array::from_fn(|i| sads[i] + self.lambda * mvd_bits(mv[i], self.mvp))
    }

    /// The best whole-sample vector reachable from `candidates` and its cost.
    pub fn integer(&self, candidates: &[Mv], method: SearchPattern) -> (Mv, u32) {
        self.descend_from(self.start(candidates), method)
    }

    /// The cheapest of the predicted vector and `candidates`, each rounded to the nearest
    /// whole-sample vector in the window, and its cost.
    pub fn start(&self, candidates: &[Mv]) -> (Mv, u32) {
        let mut best = (self.window.clamp_integer(self.mvp), u32::MAX);
        best.1 = self.sad_cost(best.0);
        for &c in candidates {
            let c = self.window.clamp_integer(c);
            if c != best.0 {
                let cost = self.sad_cost(c);
                if cost < best.1 {
                    best = (c, cost);
                }
            }
        }
        best
    }

    /// The pattern descent from `best` (a whole-sample vector in the window and its cost).
    pub fn descend_from(&self, mut best: (Mv, u32), method: SearchPattern) -> (Mv, u32) {
        const DIAMOND: [(i16, i16); 4] = [(0, -4), (0, 4), (-4, 0), (4, 0)];
        const HEXAGON: [(i16, i16); 6] = [(-8, 0), (8, 0), (-4, -8), (4, -8), (-4, 8), (4, 8)];
        if method == SearchPattern::Hexagon {
            best = self.descend(best, &HEXAGON);
        }
        self.descend(best, &DIAMOND)
    }

    /// Moves to the best neighbour in `pattern` until the centre is best. The centre a step
    /// came from is not scored again: it costs more than the one it moved to, and the best
    /// cost only falls, so it cannot win (the patterns are symmetric).
    fn descend(&self, mut best: (Mv, u32), pattern: &[(i16, i16)]) -> (Mv, u32) {
        let mut back = None;
        for _ in 0..64 {
            let centre = best.0;
            let cands: [Mv; 4] = core::array::from_fn(|i| {
                let (dx, dy) = pattern[i % pattern.len()];
                Mv::new(centre.x + dx, centre.y + dy)
            });
            if pattern.len() == 4 && cands.iter().all(|&c| self.window.contains(c)) {
                // All four in the window: one x4 kernel; the step it came from is scored
                // but not taken, so the choice (first strictly lower, in pattern order) is
                // the one the loop below makes.
                let costs = self.sad_cost4(cands);
                for (i, &(dx, dy)) in pattern.iter().enumerate() {
                    if back != Some((dx, dy)) && costs[i] < best.1 {
                        best = (cands[i], costs[i]);
                    }
                }
                if best.0 == centre {
                    break;
                }
                back = Some((centre.x - best.0.x, centre.y - best.0.y));
                continue;
            }
            for &(dx, dy) in pattern {
                let c = Mv::new(centre.x + dx, centre.y + dy);
                if back != Some((dx, dy)) && self.window.contains(c) {
                    let cost = self.sad_cost(c);
                    if cost < best.1 {
                        best = (c, cost);
                    }
                }
            }
            if best.0 == centre {
                break;
            }
            back = Some((centre.x - best.0.x, centre.y - best.0.y));
        }
        best
    }
}
