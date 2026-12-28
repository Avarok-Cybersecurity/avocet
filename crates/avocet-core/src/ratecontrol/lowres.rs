//! The cheap analysis behind rate control and scene cuts: a half-resolution copy of the
//! source luma (2x2 averages, one 8x8 block per macroblock) and two costs per block, both
//! 8x8 SATD: intra (best of DC, vertical and horizontal prediction from the neighbouring
//! half-resolution source samples) and inter (a small diamond search in the previous
//! frame's half-resolution luma, at most the intra cost), plus a 32-level luma histogram
//! for the scene-cut test. Nothing here is normative.

use super::types::FrameCost;
use crate::frame::Plane;
use crate::kernels::Kernels;
use crate::kernels::halve::half_size;
use crate::kernels::satd::satd;
use alloc::vec;
use alloc::vec::Vec;

pub(super) const B: usize = 8;
/// Search range in half-resolution samples (±16 full-resolution samples).
pub(super) const RANGE: i32 = 8;
/// A step's positions around its centre, in the order they are compared (`LowRes::ring`).
const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowRes {
    w: usize,
    h: usize,
    px: Vec<u8>,
    /// Absent where nothing reads an inter cost (`ratecontrol::reads_inter_costs`), so no
    /// scene-cut test compares histograms.
    histogram: Option<[u32; 32]>,
}

/// The 32-level histogram of the samples: four interleaved partial histograms, so that runs
/// of equal samples do not wait on one counter, summed at the end.
fn histogram_of(px: &[u8]) -> [u32; 32] {
    let mut part = [[0u32; 32]; 4];
    let (quads, rest) = px.as_chunks::<4>();
    for q in quads {
        for (h, &v) in part.iter_mut().zip(q) {
            h[usize::from(v >> 3)] += 1;
        }
    }
    for &v in rest {
        part[0][usize::from(v >> 3)] += 1;
    }
    core::array::from_fn(|i| part.iter().map(|h| h[i]).sum())
}

impl LowRes {
    /// From the (macroblock-padded) source luma, with its histogram if `histogram`.
    pub fn new(luma: &Plane, histogram: bool, k: &Kernels) -> LowRes {
        let (w, h) = (luma.width() / 2, luma.height() / 2);
        let px = half_size(luma.data(), luma.width(), (w, h), k);
        let histogram = histogram.then(|| histogram_of(&px));
        LowRes { w, h, px, histogram }
    }

    /// The picture at half its size again, without a histogram; `None` where no block fits it.
    pub(super) fn halved(&self, k: &Kernels) -> Option<LowRes> {
        let (w, h) = (self.w / 2, self.h / 2);
        let px = (w >= B && h >= B).then(|| half_size(&self.px, self.w, (w, h), k));
        px.map(|px| LowRes {
            w,
            h,
            px,
            histogram: None,
        })
    }

    /// Total variation distance between the two luma histograms, in thousandths.
    fn histogram_change(&self, prev: &LowRes) -> u16 {
        let with = "the costs of a frame that reads inter costs keep histograms";
        let (cur, prev_h) = (self.histogram.expect(with), prev.histogram.expect(with));
        let l1: u64 = cur.iter().zip(&prev_h).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        (500 * l1 / self.px.len() as u64) as u16
    }

    fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }

    pub(super) fn block(&self, x0: usize, y0: usize) -> [u8; B * B] {
        let mut out = [0u8; B * B];
        for (r, row) in out.as_chunks_mut::<B>().0.iter_mut().enumerate() {
            let at = (y0 + r) * self.w + x0;
            row.copy_from_slice(&self.px[at..at + B]);
        }
        out
    }

    /// Where the block at (x0 + dx, y0 + dy) starts in `px`, or None if it leaves the picture.
    fn shifted(&self, x0: usize, y0: usize, dx: i32, dy: i32) -> Option<usize> {
        let x = usize::try_from(x0 as i32 + dx).ok().filter(|&x| x + B <= self.w)?;
        let y = usize::try_from(y0 as i32 + dy).ok().filter(|&y| y + B <= self.h)?;
        Some(y * self.w + x)
    }

    /// The blocks one sample right, left, down and up of (x0 + mv.0, y0 + mv.1), if all four
    /// are in the picture and the search range.
    fn ring(&self, x0: usize, y0: usize, mv: (i32, i32), range: i32) -> Option<[&[u8]; 4]> {
        let (x, y) = (x0 as i32 + mv.0, y0 as i32 + mv.1);
        let room = |v: i32, n: usize| v >= 1 && v as usize + B < n;
        let inside = mv.0.abs() < range && mv.1.abs() < range && room(x, self.w) && room(y, self.h);
        inside.then(|| {
            let at = y as usize * self.w + x as usize;
            [at + 1, at - 1, at + self.w, at - self.w].map(|at| &self.px[at..])
        })
    }

    pub(super) fn intra_cost(&self, x0: usize, y0: usize, src: &[u8; B * B], k: &Kernels) -> u32 {
        let top: Option<[u8; B]> = (y0 > 0).then(|| core::array::from_fn(|i| self.at(x0 + i, y0 - 1)));
        let left: Option<[u8; B]> = (x0 > 0).then(|| core::array::from_fn(|i| self.at(x0 - 1, y0 + i)));
        let sum = |e: &[u8; B]| e.iter().map(|&v| u32::from(v)).sum::<u32>();
        let dc = match (top, left) {
            (Some(t), Some(l)) => (sum(&t) + sum(&l) + 8) >> 4,
            (Some(e), None) | (None, Some(e)) => (sum(&e) + 4) >> 3,
            (None, None) => 128,
        } as u8;
        k.lowres_intra(src, dc, top.as_ref(), left.as_ref())
    }
}

/// The least SATD of `src` against its DC prediction and, where the edges exist, its vertical
/// (from `top`) and horizontal (from `left`) ones: the portable `Kernels::lowres_intra`.
pub(crate) fn least_satd(src: &[u8; B * B], dc: u8, top: Option<&[u8; B]>, left: Option<&[u8; B]>) -> u32 {
    let satd_of = |pred: [u8; B * B]| satd(src, B, &pred, B, B, B);
    let flat = satd_of([dc; B * B]);
    let vertical = top.map(|t| satd_of(core::array::from_fn(|i| t[i % B])));
    let horizontal = left.map(|l| satd_of(core::array::from_fn(|i| l[i / B])));
    [vertical, horizontal].into_iter().flatten().fold(flat, u32::min)
}

/// Diamond search around the candidates, within `range` samples and as many steps; returns the
/// SATD at the best SAD position. The position a step came from cannot win again: away from the
/// edges its SAD is taken with the other three, at them it is left out.
pub(super) fn search(
    prev: &LowRes,
    (x0, y0): (usize, usize),
    src: &[u8; B * B],
    candidates: &[(i32, i32)],
    range: i32,
    k: &Kernels,
) -> (u32, (i32, i32)) {
    let probe = |mv: (i32, i32)| {
        prev.shifted(x0, y0, mv.0, mv.1)
            .map(|at| k.sad8(src, B, &prev.px[at..], prev.w, B))
    };
    let mut best = (u32::MAX, (0, 0));
    for (i, &mv) in candidates.iter().enumerate() {
        if candidates[..i].contains(&mv) {
            continue;
        }
        if let Some(s) = probe(mv).filter(|&s| s < best.0) {
            best = (s, mv);
        }
    }
    let mut from = None;
    for _ in 0..range {
        let centre = best.1;
        let around = AROUND.map(|d| (centre.0 + d.0, centre.1 + d.1));
        if let Some(ring) = prev.ring(x0, y0, centre, range) {
            for (s, mv) in k.sad8_x4(src, B, ring, prev.w, B).into_iter().zip(around) {
                if s < best.0 {
                    best = (s, mv);
                }
            }
        } else {
            for mv in around {
                if mv.0.abs() > range || mv.1.abs() > range || Some(mv) == from {
                    continue;
                }
                if let Some(s) = probe(mv).filter(|&s| s < best.0) {
                    best = (s, mv);
                }
            }
        }
        if best.1 == centre {
            break;
        }
        from = Some(centre);
    }
    let at = prev
        .shifted(x0, y0, best.1.0, best.1.1)
        .expect("the best position was probed");
    (k.satd(src, B, &prev.px[at..], prev.w, B, B), best.1)
}

/// The frame's costs; `prev` is the previous source frame's half-resolution luma.
pub fn frame_cost(cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
    let (bw, bh) = cur.blocks();
    let mut mvs = vec![(0i32, 0i32); bw * bh];
    let (mut intra, mut inter) = (0u64, 0u64);
    for by in 0..bh {
        for bx in 0..bw {
            let left = if bx > 0 { mvs[by * bw + bx - 1] } else { (0, 0) };
            let top = if by > 0 { mvs[(by - 1) * bw + bx] } else { (0, 0) };
            let c = block_cost(cur, prev, bx, by, left, top, k);
            intra += u64::from(c.intra);
            inter += u64::from(c.inter);
            mvs[by * bw + bx] = c.mv;
        }
    }
    cur.costs(prev, intra, inter)
}

/// One block's costs (`inter` at most `intra`; 0 without `prev`) and its vector, which the
/// blocks to its right (`left`) and below (`top`) start their search from: the costs of a
/// row can follow the row above block by block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockCost {
    pub intra: u32,
    pub inter: u32,
    pub mv: (i32, i32),
}

pub fn block_cost(
    cur: &LowRes,
    prev: Option<&LowRes>,
    bx: usize,
    by: usize,
    left: (i32, i32),
    top: (i32, i32),
    k: &Kernels,
) -> BlockCost {
    let (x0, y0) = (bx * B, by * B);
    let src = cur.block(x0, y0);
    let intra = cur.intra_cost(x0, y0, &src, k);
    let (inter, mv) = prev.map_or((0, (0, 0)), |p| {
        let (pc, mv) = search(p, (x0, y0), &src, &[(0, 0), left, top], RANGE, k);
        (pc.min(intra), mv)
    });
    BlockCost { intra, inter, mv }
}

impl LowRes {
    /// Blocks across and down.
    pub fn blocks(&self) -> (usize, usize) {
        (self.w / B, self.h / B)
    }

    /// The frame's costs from the sums of its blocks' costs.
    pub fn costs(&self, prev: Option<&LowRes>, intra: u64, inter: u64) -> FrameCost {
        let (bw, bh) = self.blocks();
        FrameCost {
            intra,
            inter: prev.map(|_| inter),
            histogram_change: prev.map(|p| self.histogram_change(p)),
            mbs: (bw * bh) as u32,
        }
    }
}
