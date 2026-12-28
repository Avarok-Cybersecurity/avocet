//! Intra_16x16: mode choice by SATD, then the 4x4 AC transform plus the Hadamard-transformed
//! DC (8.3.3, 8.5.2, 8.5.10).

use super::block::{reconstruct_dc, reconstruct16};
use super::neighbours::Neighbours;
use super::state::{MbState, level16};
use crate::intra::modes::block_at;
use crate::intra::pred16x16::{self, Edge16};
use crate::kernels::Kernels;
use crate::params::Metric;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, significant};
use crate::transform::{hadamard, quant, scale};

pub fn edges(nb: &Neighbours) -> Edge16 {
    let av = nb.ctx.avail;
    let mut top = [0u8; 16];
    top.copy_from_slice(&nb.top[..16]);
    Edge16 {
        top,
        left: nb.left,
        corner: nb.corner,
        has_top: av.b,
        has_left: av.a,
        has_corner: av.d,
    }
}

/// The cheapest allowed mode and its distortion by `metric` (mode bits are the same ue(v)
/// length class for all four, so they are left out).
pub fn choose(nb: &Neighbours, src: &[u8; 256], metric: Metric, k: &Kernels) -> (u8, u32) {
    let e = edges(nb);
    (0..4)
        .filter(|&m| pred16x16::allowed(m, &e))
        .map(|m| (m, k.distortion_n(metric, src, &pred16x16::predict(m, &e), 16)))
        .min_by_key(|&(_, cost)| cost)
        .expect("Intra_16x16 DC is always allowed")
}

/// Codes the luma predicted with `mode` into `out`: AC and DC levels, the map's luma fields
/// and the constructed samples.
pub fn encode(nb: &Neighbours, src: &[u8; 256], mode: u8, max_level: i32, k: &Kernels, out: &mut MbState) {
    let qp = nb.ctx.qp;
    let pred = pred16x16::predict(mode, &edges(nb));
    let MbState { head, levels, .. } = out;
    let (coef, map) = (&mut levels.luma, &mut head.map);
    // Entry 0 of every block is left its DC coefficient, for the luma DC transform.
    let coded = k
        .quant_luma(coef, src, &pred, quant16(qp, quant::DeadZone::Intra), true)
        .nonzero;
    map.luma = [0; 16];
    for blk in bits(coded) {
        map.luma[blk] = significant(&coef[blk]) & !1;
    }
    let dc = core::array::from_fn(|raster| i32::from(coef[block_at(raster % 4, raster / 4)][0]));
    let dc_levels = quant::quant_luma_dc(&hadamard::forward_luma_dc(&dc), qp, max_level);
    levels.luma_dc = dc_levels.map(level16);
    map.luma_dc = significant(&levels.luma_dc);
    construct(&pred, qp, k, out);
}

/// Constructs the luma from its prediction and the levels `out.head.map` names.
pub fn construct(pred: &[u8; 256], qp: u8, k: &Kernels, out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let (coef, map) = (&levels.luma, &head.map);
    let dc = levels.luma_dc.map(i32::from);
    let dc_scaled = scale::luma_dc(&hadamard::inverse_luma_dc(&dc), qp);
    recon.y = *pred;
    for (raster, &dc) in dc_scaled.iter().enumerate() {
        let (bx, by) = (raster % 4, raster / 4);
        let blk = block_at(bx, by);
        let at = 16 * 4 * by + 4 * bx;
        if map.luma[blk] != 0 {
            reconstruct16(k, &mut recon.y[at..], &pred[at..], 16, &coef[blk], qp, Some(dc));
        } else {
            reconstruct_dc(&mut recon.y[at..], &pred[at..], 16, dc);
        }
    }
}
