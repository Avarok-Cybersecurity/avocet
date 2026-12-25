//! Intra_16x16: mode choice by SATD, then the 4x4 AC transform plus the Hadamard-transformed
//! DC (8.3.3, 8.5.2, 8.5.10).

use super::block::{reconstruct_dc, reconstruct16};
use super::neighbours::Neighbours;
use crate::intra::modes::block_at;
use crate::intra::pred16x16::{self, Edge16};
use crate::kernels::Kernels;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, scan, scan_into, significant};
use crate::transform::{hadamard, quant, scale};

#[derive(Clone, Debug)]
pub struct Intra16x16 {
    pub mode: u8,
    /// Intra16x16DCLevel in zig-zag order.
    pub dc_levels: [i32; 16],
    /// AC levels per luma4x4BlkIdx, zig-zag order, entry 0 zero.
    pub ac_levels: [[i32; 16]; 16],
    /// TotalCoeff of each of `ac_levels`' lists.
    pub ac_counts: [u8; 16],
    pub recon: [u8; 256],
}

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

/// The cheapest allowed mode and its SATD cost (mode bits are the same ue(v) length
/// class for all four, so they are left out).
pub fn choose(nb: &Neighbours, src: &[u8; 256], k: &Kernels) -> (u8, u32) {
    let e = edges(nb);
    (0..4)
        .filter(|&m| pred16x16::allowed(m, &e))
        .map(|m| (m, k.satd_n(src, &pred16x16::predict(m, &e), 16)))
        .min_by_key(|&(_, cost)| cost)
        .expect("Intra_16x16 DC is always allowed")
}

pub fn encode(nb: &Neighbours, src: &[u8; 256], mode: u8, max_level: i32, k: &Kernels) -> Intra16x16 {
    let qp = nb.ctx.qp;
    let pred = pred16x16::predict(mode, &edges(nb));
    let mut coef = [[0i16; 16]; 16];
    // Entry 0 of every block is left its DC coefficient, for the luma DC transform.
    let coded = k
        .quant_luma(&mut coef, src, &pred, quant16(qp, quant::DeadZone::Intra), true)
        .nonzero;
    let (mut ac_levels, mut ac_counts) = ([[0i32; 16]; 16], [0u8; 16]);
    for blk in bits(coded) {
        let sig = significant(&coef[blk]) & !1;
        scan_into(&mut ac_levels[blk], &coef[blk], sig);
        ac_counts[blk] = sig.count_ones() as u8;
    }
    let dc = core::array::from_fn(|raster| i32::from(coef[block_at(raster % 4, raster / 4)][0]));
    let dc_levels = quant::quant_luma_dc(&hadamard::forward_luma_dc(&dc), qp, max_level);
    let dc_scaled = scale::luma_dc(&hadamard::inverse_luma_dc(&dc_levels), qp);
    let mut recon = pred;
    for (raster, &dc) in dc_scaled.iter().enumerate() {
        let (bx, by) = (raster % 4, raster / 4);
        let blk = block_at(bx, by);
        let at = 16 * 4 * by + 4 * bx;
        if coded >> blk & 1 != 0 {
            reconstruct16(k, &mut recon[at..], &pred[at..], 16, &coef[blk], qp, Some(dc));
        } else {
            reconstruct_dc(&mut recon[at..], &pred[at..], 16, dc);
        }
    }
    Intra16x16 {
        mode,
        dc_levels: scan(&dc_levels),
        ac_levels,
        ac_counts,
        recon,
    }
}
