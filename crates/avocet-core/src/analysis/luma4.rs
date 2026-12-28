//! Intra_4x4: per-block mode search, then coding and reconstruction of each block before the
//! next one is predicted from it (8.3.1, 8.5.1).

use super::block::{reconstruct_into, residual, take4, transform_quant};
use super::cost::i4x4_mode_bits;
use super::neighbours::Neighbours;
use super::state::level16;
use crate::intra::modes::{block_neighbour_modes, block_origin, predicted_mode};
use crate::intra::pred4x4::{self, Edge4};
use crate::kernels::Kernels;
use crate::params::Metric;
use crate::transform::scan::significant;

#[derive(Clone, Debug)]
pub struct Intra4x4 {
    pub cost: u32,
    pub modes: [u8; 16],
    /// Levels per luma4x4BlkIdx, raster order, and which are not zero (`LevelMap::luma`).
    pub levels: [[i16; 16]; 16],
    pub map: [u16; 16],
    pub recon: [u8; 256],
}

/// The edges of block `blk`, from the macroblock's own constructed samples where they lie
/// inside it and from `nb` otherwise (8.3.1.2, including the top-right substitution).
pub fn block_edges(blk: usize, rec: &[u8; 256], nb: &Neighbours) -> Edge4 {
    let (xo, yo) = block_origin(blk);
    let av = nb.ctx.avail;
    let mut e = Edge4 {
        top: [0; 8],
        left: [0; 4],
        corner: 0,
        has_top: false,
        has_left: false,
        has_corner: false,
    };
    let inner_top = |x: usize| rec[(yo - 1) * 16 + x];
    if yo > 0 {
        e.has_top = true;
        (0..4).for_each(|i| e.top[i] = inner_top(xo + i));
    } else if av.b {
        e.has_top = true;
        e.top[..4].copy_from_slice(&nb.top[xo..xo + 4]);
    }
    let top_right = if yo > 0 {
        (xo + 4 < 16 && blk != 3 && blk != 11).then(|| core::array::from_fn::<u8, 4, _>(|i| inner_top(xo + 4 + i)))
    } else if xo + 4 < 16 {
        av.b.then(|| core::array::from_fn(|i| nb.top[xo + 4 + i]))
    } else {
        av.c.then(|| core::array::from_fn(|i| nb.top[16 + i]))
    };
    match top_right {
        Some(tr) => e.top[4..].copy_from_slice(&tr),
        None => {
            let last = e.top[3];
            e.top[4..].fill(last);
        }
    }
    if xo > 0 {
        e.has_left = true;
        (0..4).for_each(|i| e.left[i] = rec[(yo + i) * 16 + xo - 1]);
    } else if av.a {
        e.has_left = true;
        e.left.copy_from_slice(&nb.left[yo..yo + 4]);
    }
    (e.has_corner, e.corner) = match (xo > 0, yo > 0) {
        (true, true) => (true, rec[(yo - 1) * 16 + xo - 1]),
        (false, true) => (av.a, nb.left[yo - 1]),
        (true, false) => (av.b, nb.top[xo - 1]),
        (false, false) => (av.d, nb.corner),
    };
    e
}

/// Codes the sixteen blocks in order, or stops with `None` once the running cost reaches
/// `limit` (every block adds a non-negative cost, so the full cost would reach it too).
pub fn encode(
    nb: &Neighbours,
    src: &[u8; 256],
    lambda: u32,
    max_level: i32,
    m: Metric,
    k: &Kernels,
    limit: u32,
) -> Option<Intra4x4> {
    let plain = |_: usize, res: &[i32; 16]| transform_quant(res, nb.ctx.qp, max_level, false).0.map(level16);
    encode_with(nb, src, lambda, m, k, limit, plain)
}

/// `encode` with the levels `quantise` makes of each block's residual.
pub fn encode_with(
    nb: &Neighbours,
    src: &[u8; 256],
    lambda: u32,
    m: Metric,
    k: &Kernels,
    limit: u32,
    mut quantise: impl FnMut(usize, &[i32; 16]) -> [i16; 16],
) -> Option<Intra4x4> {
    let qp = nb.ctx.qp;
    let mut out = Intra4x4 {
        cost: 0,
        modes: [0; 16],
        levels: [[0; 16]; 16],
        map: [0; 16],
        recon: [0; 256],
    };
    for blk in 0..16 {
        let (xo, yo) = block_origin(blk);
        let e = block_edges(blk, &out.recon, nb);
        let (a, b) = block_neighbour_modes(blk, &out.modes, &nb.left_modes, &nb.top_modes);
        let predicted = predicted_mode(a, b);
        let s = take4(src, 16, xo, yo);
        let line = pred4x4::Line::new(&e);
        let (mut best, mut best_cost) = (pred4x4::DC, u32::MAX);
        let satd = (m == Metric::Satd).then(|| line.satd_all(&s, k));
        for mode in (0..9).filter(|&m| pred4x4::allowed(m, &e)) {
            let distortion = match satd {
                Some(d) => d[usize::from(mode)],
                None => k.distortion4x4(m, &s, &line.predict(mode)),
            };
            let cost = distortion + lambda * i4x4_mode_bits(mode == predicted);
            if cost < best_cost {
                (best, best_cost) = (mode, cost);
            }
        }
        let pred = line.predict(best);
        out.levels[blk] = quantise(blk, &residual(&s, &pred));
        let levels = out.levels[blk].map(i32::from);
        reconstruct_into(k, &mut out.recon[16 * yo + xo..], 16, &pred, 4, &levels, qp, false);
        out.modes[blk] = best;
        out.map[blk] = significant(&out.levels[blk]);
        out.cost += best_cost;
        if out.cost >= limit {
            return None;
        }
    }
    Some(out)
}
