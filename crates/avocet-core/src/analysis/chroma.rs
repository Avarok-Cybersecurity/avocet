//! Chroma: one mode for both components chosen by SATD, then per component four 4x4 AC
//! blocks plus the 2x2 DC transform (8.3.4, 8.5.4, 8.5.11).

use super::block::{reconstruct_into, to_scan};
use super::cost::chroma_mode_bits;
use super::neighbours::Neighbours;
use crate::intra::chroma::{self, EdgeC};
use crate::kernels::Kernels;
use crate::transform::quant::DeadZone;
use crate::transform::{hadamard, quant, scale};

#[derive(Clone, Debug)]
pub struct Chroma {
    pub mode: u8,
    /// ChromaDCLevel per component, raster order c00 c01 c10 c11 (8-304).
    pub dc_levels: [[i32; 4]; 2],
    /// AC levels per component and chroma4x4BlkIdx, zig-zag order, entry 0 zero.
    pub ac_levels: [[[i32; 16]; 4]; 2],
    pub recon: [[u8; 64]; 2],
}

pub fn edges(nb: &Neighbours, c: usize) -> EdgeC {
    let av = nb.ctx.avail;
    EdgeC {
        top: nb.top_c[c],
        left: nb.left_c[c],
        corner: nb.corner_c[c],
        has_top: av.b,
        has_left: av.a,
        has_corner: av.d,
    }
}

pub fn choose(nb: &Neighbours, src: [&[u8; 64]; 2], lambda: u32, k: &Kernels) -> u8 {
    let e = [edges(nb, 0), edges(nb, 1)];
    (0..4)
        .filter(|&m| chroma::allowed(m, &e[0]))
        .min_by_key(|&m| {
            let d: u32 = (0..2).map(|c| k.satd_n(src[c], &chroma::predict(m, &e[c]), 8)).sum();
            d + lambda * chroma_mode_bits(m)
        })
        .expect("intra chroma DC is always allowed")
}

pub fn encode(nb: &Neighbours, src: [&[u8; 64]; 2], mode: u8, qpc: u8, max_level: i32, k: &Kernels) -> Chroma {
    let pred = [0, 1].map(|c| chroma::predict(mode, &edges(nb, c)));
    let mut out = encode_pred(src, &pred, qpc, max_level, (DeadZone::Intra, 0), k);
    out.mode = mode;
    out
}

/// The levels of one component against its prediction: ChromaDCLevel (raster) and the AC
/// levels per chroma4x4BlkIdx in raster order within each block, entry 0 zero.
/// Below `limit` (a sum of squared differences; 0: no limit) the residual codes nothing.
fn component_levels(
    src: &[u8; 64],
    pred: &[u8; 64],
    qpc: u8,
    max_level: i32,
    (dz, limit): (DeadZone, u32),
    k: &Kernels,
) -> ([i32; 4], [[i32; 16]; 4]) {
    if limit > 0 && energy(src, pred) < limit {
        return ([0; 4], [[0; 16]; 4]);
    }
    let (mut ac, dc) = k.sub_quant8x8(src, 8, pred, 8, &quant::quant4(qpc, dz, max_level));
    // The DC coefficients go through the 2x2 transform instead.
    ac.iter_mut().for_each(|b| b[0] = 0);
    if dz == DeadZone::Inter && super::inter_code::chroma_ac_is_noise(&ac) {
        ac = [[0; 16]; 4];
    }
    (
        quant::quant_chroma_dc_dz(&hadamard::chroma_dc(&dc), qpc, max_level, dz),
        ac,
    )
}

/// The sum of squared differences between a component and its prediction.
fn energy(src: &[u8; 64], pred: &[u8; 64]) -> u32 {
    src.iter()
        .zip(pred)
        .map(|(&a, &b)| {
            let d = u32::from(a.abs_diff(b));
            d * d
        })
        .sum()
}

/// Whether both components code no level at all against the given predictions (the
/// levels `encode_pred` would produce are all zero).
pub fn codes_nothing(
    src: [&[u8; 64]; 2],
    preds: &[[u8; 64]; 2],
    qpc: u8,
    max_level: i32,
    dz: (DeadZone, u32),
    k: &Kernels,
) -> bool {
    (0..2).all(|c| {
        let (dc, ac) = component_levels(src[c], &preds[c], qpc, max_level, dz, k);
        dc == [0; 4] && ac == [[0; 16]; 4]
    })
}

/// Codes both components against the given predictions; `mode` is left 0. `dz` is the dead
/// zone and the energy below which a component codes nothing (0: none).
pub fn encode_pred(
    src: [&[u8; 64]; 2],
    preds: &[[u8; 64]; 2],
    qpc: u8,
    max_level: i32,
    dz: (DeadZone, u32),
    k: &Kernels,
) -> Chroma {
    let mut out = Chroma {
        mode: 0,
        dc_levels: [[0; 4]; 2],
        ac_levels: [[[0; 16]; 4]; 2],
        recon: [[0; 64]; 2],
    };
    for c in 0..2 {
        let pred = preds[c];
        let (dc_levels, ac) = component_levels(src[c], &pred, qpc, max_level, dz, k);
        let dc_scaled = scale::chroma_dc(&hadamard::chroma_dc(&dc_levels), qpc);
        for blk in 0..4 {
            let (bx, by) = (4 * (blk % 2), 4 * (blk / 2));
            let mut lv = ac[blk];
            lv[0] = dc_scaled[blk];
            let at = 8 * by + bx;
            reconstruct_into(k, &mut out.recon[c][at..], 8, &pred[at..], 8, &lv, qpc, true);
        }
        out.dc_levels[c] = dc_levels;
        out.ac_levels[c] = ac.map(|l| to_scan(&l));
    }
    out
}
