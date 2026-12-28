//! Motion search over one reference: exhaustive at quarter resolution for a 64x64 area, a descent at
//! half resolution for each 32x32 area and at full resolution for each 16x16 area, then half and
//! quarter samples with the real filter (four half-sample neighbours, then the two quarter-sample
//! ones toward the cheaper sides). SAD throughout, by avocet's own kernels.

use crate::interp::{Filters, Source};
use crate::picture::{Picture, Plane, Pyramid};
use avocet_core::kernels::Kernels;

/// Eighths of a luma sample, as in the stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mv {
    pub x: i32,
    pub y: i32,
}

impl Mv {
    /// Where `plane` is read for a block at (x, y); `unit` is 8 for luma, 16 for chroma.
    #[inline(always)]
    pub fn source(self, plane: &Plane, x: usize, y: usize, unit: i32) -> Source {
        let whole = |p: usize, v: i32| p as i32 + v.div_euclid(unit);
        let at = plane.at(0, 0) as i32 + whole(y, self.y) * plane.stride as i32 + whole(x, self.x);
        let sixteenths = |v: i32| (v.rem_euclid(unit) * 16 / unit) as usize;
        Source {
            at: at as usize,
            x: sixteenths(self.x),
            y: sixteenths(self.y),
        }
    }
}

/// Whole-sample steps of the exhaustive search each way, at quarter resolution.
const REACH: i32 = 8;
/// How far a 16x16 block may lie outside the picture, in luma samples.
const OUTSIDE: i32 = 56;

/// One level's block of 16x16 samples and where it is searched.
struct Level<'a> {
    k: &'a Kernels,
    src: &'a Plane,
    reference: &'a Plane,
    x: usize,
    y: usize,
    lambda: u32,
}

impl Level<'_> {
    /// `v` moved to where the block stays within `OUTSIDE` of the picture.
    fn clamp(&self, v: Mv) -> Mv {
        let one = |v: i32, p: usize, size: usize| v.clamp(-OUTSIDE - p as i32, size as i32 - 16 + OUTSIDE - p as i32);
        Mv {
            x: one(v.x, self.x, self.src.width),
            y: one(v.y, self.y, self.src.height),
        }
    }

    /// Costs of four whole-sample vectors: SAD and lambda times the distance from `from`.
    #[inline(always)]
    fn cost4(&self, v: [Mv; 4], from: Mv) -> [u32; 4] {
        let r = v.map(|v| {
            let at = self.reference.at(0, 0) as i32
                + (self.y as i32 + v.y) * self.reference.stride as i32
                + self.x as i32
                + v.x;
            &self.reference.data[at as usize..]
        });
        let src = &self.src.data[self.src.at(self.x, self.y)..];
        let sad = self.k.sad16_x4(src, self.src.stride, r, self.reference.stride, 16);
        core::array::from_fn(|i| sad[i] + self.lambda * (v[i].x.abs_diff(from.x) + v[i].y.abs_diff(from.y)))
    }

    fn best(&self, v: [Mv; 4], from: Mv, best: &mut (u32, Mv)) {
        for (cost, v) in self.cost4(v, from).into_iter().zip(v) {
            if cost < best.0 {
                *best = (cost, v);
            }
        }
    }

    fn exhaustive(&self) -> Mv {
        let mut best = (u32::MAX, Mv::default());
        for y in -REACH..=REACH {
            for x in (-REACH..REACH).step_by(4) {
                let row = core::array::from_fn(|i| self.clamp(Mv { x: x + i as i32, y }));
                self.best(row, Mv::default(), &mut best);
            }
        }
        best.1
    }

    /// From the best of four starts, steps to the best of four neighbours while that helps.
    fn descend(&self, starts: [Mv; 4]) -> (u32, Mv) {
        let from = self.clamp(starts[0]);
        let mut best = (u32::MAX, from);
        self.best(starts.map(|v| self.clamp(v)), from, &mut best);
        for _ in 0..16 {
            let c = best.1;
            let near = [(0, -1), (-1, 0), (1, 0), (0, 1)].map(|(x, y)| self.clamp(Mv { x: c.x + x, y: c.y + y }));
            self.best(near, from, &mut best);
            if best.1 == c {
                break;
            }
        }
        best
    }
}

/// The search of one picture against its reference.
pub struct Search<'a> {
    pub k: &'a Kernels,
    pub filters: &'a Filters,
    pub src: &'a Picture,
    pub small: &'a Pyramid,
    pub reference: &'a Picture,
    pub reference_small: &'a Pyramid,
    pub lambda: u32,
}

impl Search<'_> {
    /// The upper levels' vectors, in whole luma samples, one per 32x32 area.
    pub fn coarse(&self) -> Vec<Mv> {
        let (wide, high) = (self.src.y.width / 32, self.src.y.height / 32);
        let mut out = vec![Mv::default(); wide * high];
        let level = |src, reference, x, y| Level {
            k: self.k,
            src,
            reference,
            x,
            y,
            lambda: self.lambda,
        };
        for y in 0..high / 2 {
            for x in 0..wide / 2 {
                let q = level(&self.small.quarter, &self.reference_small.quarter, 16 * x, 16 * y).exhaustive();
                let q = Mv { x: 2 * q.x, y: 2 * q.y };
                for i in 0..4 {
                    let (bx, by) = (2 * x + i % 2, 2 * y + i / 2);
                    let near = |ok: bool, at: usize| if ok { out[at] } else { Mv::default() };
                    let left = near(bx > 0, (by * wide + bx).wrapping_sub(1));
                    let above = near(by > 0, (by * wide + bx).wrapping_sub(wide));
                    let halved = |v: Mv| Mv { x: v.x / 2, y: v.y / 2 };
                    let starts = [q, halved(left), halved(above), Mv::default()];
                    let h = level(&self.small.half, &self.reference_small.half, 16 * bx, 16 * by)
                        .descend(starts)
                        .1;
                    out[by * wide + bx] = Mv { x: 2 * h.x, y: 2 * h.y };
                }
            }
        }
        out
    }

    /// The vector of the 16x16 block at (x, y) and its SAD; `left` is its left neighbour's.
    pub fn block(&self, coarse: &[Mv], left: Mv, x: usize, y: usize) -> (u32, Mv) {
        let (src, reference) = (&self.src.y, &self.reference.y);
        let level = Level {
            k: self.k,
            src,
            reference,
            x,
            y,
            lambda: self.lambda,
        };
        let start = coarse[y / 32 * (src.width / 32) + x / 32];
        let near = Mv {
            x: (left.x + 4) >> 3,
            y: (left.y + 4) >> 3,
        };
        let (_, whole) = level.descend([start, near, Mv::default(), start]);
        let block = &src.data[src.at(x, y)..];
        let mut pred = [0; 256];
        let mut cost = |v: Mv| {
            self.filters.luma16(
                &reference.data,
                reference.stride,
                v.source(reference, x, y, 8),
                &mut pred,
            );
            self.k.sad16(block, src.stride, &pred, 16, 16) + self.lambda
        };
        let centre = Mv {
            x: 8 * whole.x,
            y: 8 * whole.y,
        };
        let at = centre.source(reference, x, y, 8).at;
        let mut best = (
            self.k
                .sad16(block, src.stride, &reference.data[at..], reference.stride, 16),
            centre,
        );
        let by = |x: i32, y: i32| move |c: Mv| Mv { x: c.x + x, y: c.y + y };
        let half = [by(-4, 0), by(4, 0), by(0, -4), by(0, 4)].map(|step| (cost(step(centre)), step(centre)));
        for h in half {
            best = if h.0 < best.0 { h } else { best };
        }
        let c = best.1;
        let toward = |a: u32, b: u32| if a < b { -2 } else { 2 };
        for v in [
            by(toward(half[0].0, half[1].0), 0)(c),
            by(0, toward(half[2].0, half[3].0))(c),
        ] {
            let d = cost(v);
            best = if d < best.0 { (d, v) } else { best };
        }
        best
    }

    /// The cheaper way, timed as headroom: half samples as averages of two whole ones in one kernel,
    /// quarter samples from the parabola through the costs. Returns the least SAD seen.
    pub fn block_by_averages(&self, whole: Mv, x: usize, y: usize) -> (u32, Mv) {
        let (src, reference) = (&self.src.y, &self.reference.y);
        let at = whole.source(reference, x, y, 8).at;
        let r = |dx: isize, dy: isize| &reference.data[at.wrapping_add_signed(dy * reference.stride as isize + dx)..];
        let pairs = [
            [r(0, 0), r(0, -1)],
            [r(0, 0), r(-1, 0)],
            [r(0, 0), r(1, 0)],
            [r(0, 0), r(0, 1)],
        ];
        let [up, left, right, down] =
            self.k
                .sad_avg16_x4(&src.data[src.at(x, y)..], src.stride, pairs, reference.stride, 16);
        let toward = |a: u32, b: u32| if a < b { -1 } else { i32::from(b < a) };
        let v = Mv {
            x: whole.x + 2 * toward(left, right),
            y: whole.y + 2 * toward(up, down),
        };
        (up.min(left).min(right).min(down), v)
    }
}
