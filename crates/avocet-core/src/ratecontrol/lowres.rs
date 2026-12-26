//! The cheap analysis behind rate control and scene cuts: a half-resolution copy of the
//! source luma (2x2 averages, one 8x8 block per macroblock) and two costs per block, both
//! 8x8 SATD: intra (best of DC, vertical and horizontal prediction from the neighbouring
//! half-resolution source samples) and inter (a small diamond search in the previous
//! frame's half-resolution luma, at most the intra cost), plus a 32-level luma histogram
//! for the scene-cut test. Nothing here is normative.

use super::types::FrameCost;
use crate::frame::Plane;
use crate::kernels::Kernels;
use alloc::vec;
use alloc::vec::Vec;

const B: usize = 8;
/// Search range in half-resolution samples (±16 full-resolution samples).
const RANGE: i32 = 8;
/// Diamond steps per block.
const STEPS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowRes {
    w: usize,
    h: usize,
    px: Vec<u8>,
    histogram: [u32; 32],
}

impl LowRes {
    /// From the (macroblock-padded) source luma.
    pub fn new(luma: &Plane) -> LowRes {
        let (w, h) = (luma.width() / 2, luma.height() / 2);
        let mut px = vec![0u8; w * h];
        for (y, out) in px.chunks_exact_mut(w).enumerate() {
            let (r0, r1) = (&luma.row(2 * y)[..2 * w], &luma.row(2 * y + 1)[..2 * w]);
            let (pairs0, pairs1) = (r0.as_chunks::<2>().0, r1.as_chunks::<2>().0);
            for ((o, a), b) in out.iter_mut().zip(pairs0).zip(pairs1) {
                let s = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
                *o = ((s + 2) >> 2) as u8;
            }
        }
        // Four interleaved partial histograms, so that runs of equal samples do not wait on
        // one counter, summed at the end.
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
        let histogram: [u32; 32] = core::array::from_fn(|i| part.iter().map(|h| h[i]).sum());
        LowRes { w, h, px, histogram }
    }

    /// Total variation distance between the two luma histograms, in thousandths.
    fn histogram_change(&self, prev: &LowRes) -> u16 {
        let l1: u64 = self
            .histogram
            .iter()
            .zip(&prev.histogram)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        (500 * l1 / self.px.len() as u64) as u16
    }

    fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }

    fn block(&self, x0: usize, y0: usize) -> [u8; B * B] {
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

    fn intra_cost(&self, x0: usize, y0: usize, src: &[u8; B * B], k: &Kernels) -> u32 {
        let top: Option<[u8; B]> = (y0 > 0).then(|| core::array::from_fn(|i| self.at(x0 + i, y0 - 1)));
        let left: Option<[u8; B]> = (x0 > 0).then(|| core::array::from_fn(|i| self.at(x0 - 1, y0 + i)));
        let sum = |e: &[u8; B]| e.iter().map(|&v| u32::from(v)).sum::<u32>();
        let dc = match (top, left) {
            (Some(t), Some(l)) => (sum(&t) + sum(&l) + 8) >> 4,
            (Some(e), None) | (None, Some(e)) => (sum(&e) + 4) >> 3,
            (None, None) => 128,
        } as u8;
        let mut best = k.satd_n(src, &[dc; B * B], B);
        if let Some(t) = top {
            best = best.min(k.satd_n(src, &core::array::from_fn::<u8, 64, _>(|i| t[i % B]), B));
        }
        if let Some(l) = left {
            best = best.min(k.satd_n(src, &core::array::from_fn::<u8, 64, _>(|i| l[i / B]), B));
        }
        best
    }
}

/// Diamond search around the candidates; returns the SATD at the best SAD position. A
/// position already probed is not probed again (its SAD did not win then and cannot now).
fn inter_cost(
    prev: &LowRes,
    x0: usize,
    y0: usize,
    src: &[u8; B * B],
    candidates: &[(i32, i32); 3],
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
    for _ in 0..STEPS {
        let centre = best.1;
        let mvs = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|d| (centre.0 + d.0, centre.1 + d.1));
        let inside = mvs.map(|mv| {
            (mv.0.abs() <= RANGE && mv.1.abs() <= RANGE)
                .then(|| prev.shifted(x0, y0, mv.0, mv.1))
                .flatten()
        });
        // All four in the picture: one call for the four SADs (the step's order of
        // comparison below is unchanged, so the same position wins).
        let sads: [Option<u32>; 4] = match inside {
            [Some(a), Some(b), Some(c), Some(d)] => k
                .sad8_x4(
                    src,
                    B,
                    [&prev.px[a..], &prev.px[b..], &prev.px[c..], &prev.px[d..]],
                    prev.w,
                    B,
                )
                .map(Some),
            _ => inside.map(|at| at.map(|at| k.sad8(src, B, &prev.px[at..], prev.w, B))),
        };
        for (mv, sad) in mvs.into_iter().zip(sads) {
            if Some(mv) == from {
                continue;
            }
            if let Some(s) = sad.filter(|&s| s < best.0) {
                best = (s, mv);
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
        let (pc, mv) = inter_cost(p, x0, y0, &src, &[(0, 0), left, top], k);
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
