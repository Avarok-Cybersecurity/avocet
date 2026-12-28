//! Intra_8x8: per-block mode search on the filtered reference samples, then the 8x8 transform,
//! quantisation and reconstruction of each block before the next is predicted from it (8.3.2,
//! 8.5.3, 8.5.13).

use super::cost::i4x4_mode_bits;
use super::neighbours::Neighbours;
use super::state::level16;
use crate::intra::modes::{block8_neighbour_modes, predicted_mode};
use crate::intra::pred8x8::{self, Edge8};
use crate::kernels::Kernels;
use crate::params::Metric;
use crate::transform::quant::{DeadZone, quant8};
use crate::transform::{scale::scale8, scan};

#[derive(Clone, Debug)]
pub struct Intra8x8 {
    pub cost: u32,
    pub modes: [u8; 4],
    /// Levels and which are not zero, as `Levels::luma` and `LevelMap::luma` hold 8x8 blocks.
    pub levels: [[i16; 16]; 16],
    pub map: [u16; 16],
    pub recon: [u8; 256],
}

/// Upper-left sample of 8x8 block `b8` (6.4.5).
pub const fn origin8(b8: usize) -> (usize, usize) {
    (8 * (b8 % 2), 8 * (b8 / 2))
}

pub fn take8(src: &[u8; 256], b8: usize) -> [u8; 64] {
    let (xo, yo) = origin8(b8);
    let mut out = [0u8; 64];
    for (r, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        row.copy_from_slice(&src[(yo + r) * 16 + xo..][..8]);
    }
    out
}

pub fn put8(dst: &mut [u8; 256], b8: usize, blk: &[u8; 64]) {
    let (xo, yo) = origin8(b8);
    for r in 0..8 {
        dst[(yo + r) * 16 + xo..(yo + r) * 16 + xo + 8].copy_from_slice(&blk[8 * r..8 * r + 8]);
    }
}

/// The edges of 8x8 block `b8` (8.3.2.2): from the macroblock's own constructed samples inside
/// it, from `nb` outside; the top-right is block 1 for block 2, macroblock C for block 1, the
/// macroblock above for block 0, and never available for block 3.
pub fn block_edges8(b8: usize, rec: &[u8; 256], nb: &Neighbours) -> Edge8 {
    let (xo, yo) = origin8(b8);
    let av = nb.ctx.avail;
    let mut e = Edge8 {
        top: [0; 16],
        left: [0; 8],
        corner: 0,
        has_top: false,
        has_left: false,
        has_corner: false,
    };
    let top_right: Option<[u8; 8]> = match b8 {
        0 => av.b.then(|| core::array::from_fn(|i| nb.top[8 + i])),
        1 => av.c.then(|| core::array::from_fn(|i| nb.top[16 + i])),
        2 => Some(core::array::from_fn(|i| rec[7 * 16 + 8 + i])),
        _ => None,
    };
    if yo > 0 {
        e.has_top = true;
        (0..8).for_each(|i| e.top[i] = rec[(yo - 1) * 16 + xo + i]);
    } else if av.b {
        e.has_top = true;
        e.top[..8].copy_from_slice(&nb.top[xo..xo + 8]);
    }
    let last = e.top[7];
    e.top[8..].copy_from_slice(&top_right.unwrap_or([last; 8]));
    if xo > 0 {
        e.has_left = true;
        (0..8).for_each(|i| e.left[i] = rec[(yo + i) * 16 + xo - 1]);
    } else if av.a {
        e.has_left = true;
        e.left.copy_from_slice(&nb.left[yo..yo + 8]);
    }
    (e.has_corner, e.corner) = match (xo > 0, yo > 0) {
        (true, true) => (true, rec[(yo - 1) * 16 + xo - 1]),
        (false, true) => (av.a, nb.left[yo - 1]),
        (true, false) => (av.b, nb.top[xo - 1]),
        (false, false) => (av.d, nb.corner),
    };
    e
}

/// Codes the four blocks in order, or stops with `None` once the running cost reaches
/// `limit` (as `luma4::encode`).
pub fn encode(
    nb: &Neighbours,
    src: &[u8; 256],
    lambda: u32,
    max_level: i32,
    m: Metric,
    k: &Kernels,
    limit: u32,
) -> Option<Intra8x8> {
    let q = quant8(nb.ctx.qp, DeadZone::Intra, max_level);
    encode_with(nb, src, lambda, m, k, limit, |_, s, pred| k.dct8_quant(s, pred, &q))
}

/// `encode` with the levels `quantise` makes of each block and its prediction.
pub fn encode_with(
    nb: &Neighbours,
    src: &[u8; 256],
    lambda: u32,
    m: Metric,
    k: &Kernels,
    limit: u32,
    mut quantise: impl FnMut(usize, &[u8; 64], &[u8; 64]) -> [i32; 64],
) -> Option<Intra8x8> {
    let scaling = scale8(nb.ctx.qp);
    let mut out = Intra8x8 {
        cost: 0,
        modes: [0; 4],
        levels: [[0; 16]; 16],
        map: [0; 16],
        recon: [0; 256],
    };
    for b8 in 0..4 {
        let e = block_edges8(b8, &out.recon, nb);
        let f = pred8x8::filter(&e);
        let (a, b) = block8_neighbour_modes(b8, &out.modes, &nb.left_modes, &nb.top_modes);
        let predicted = predicted_mode(a, b);
        let s = take8(src, b8);
        let (mut best, mut best_cost, mut best_pred) = (pred8x8::DC, u32::MAX, [0u8; 64]);
        for mode in (0..9).filter(|&m| pred8x8::allowed(m, &e)) {
            let pred = pred8x8::predict(mode, &f);
            let cost = k.distortion_n(m, &s, &pred, 8) + lambda * i4x4_mode_bits(mode == predicted);
            if cost < best_cost {
                (best, best_cost, best_pred) = (mode, cost, pred);
            }
        }
        let levels = quantise(b8, &s, &best_pred);
        put8(&mut out.recon, b8, &k.dct8_recon(&best_pred, &levels, &scaling));
        out.modes[b8] = best;
        let levels = levels.map(level16);
        out.levels.as_flattened_mut()[64 * b8..64 * b8 + 64].copy_from_slice(&levels);
        out.map[4 * b8..4 * b8 + 4].copy_from_slice(&scan::significant8(&levels));
        out.cost += best_cost;
        if out.cost >= limit {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::take8;
    use crate::analysis::block::take4;

    #[test]
    fn an_8x8_block_is_its_samples_in_raster_order() {
        let src: [u8; 256] = core::array::from_fn(|i| i as u8);
        for b8 in 0..4 {
            let (x, y) = (8 * (b8 % 2), 8 * (b8 / 2));
            let want: [u8; 64] = core::array::from_fn(|k| (16 * (y + k / 8) + x + k % 8) as u8);
            assert_eq!(take8(&src, b8), want, "8x8 block {b8}");
        }
    }

    #[test]
    fn a_4x4_block_is_its_samples_in_raster_order() {
        let src: [u8; 256] = core::array::from_fn(|i| i as u8);
        for (n, x, y) in [(16, 0, 0), (16, 12, 12), (16, 4, 8), (8, 4, 4), (4, 0, 0)] {
            let want: [u8; 16] = core::array::from_fn(|k| (n * (y + k / 4) + x + k % 4) as u8);
            assert_eq!(take4(&src, n, x, y), want, "4x4 at ({x}, {y}) of width {n}");
        }
    }
}
