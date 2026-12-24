//! Intra_16x16: mode choice by SATD, then the 4x4 AC transform plus the Hadamard-transformed
//! DC (8.3.3, 8.5.2, 8.5.10).

use super::block::{put4, reconstruct, take4, to_scan};
use super::neighbours::Neighbours;
use crate::intra::modes::block_at;
use crate::intra::pred16x16::{self, Edge16};
use crate::kernels::Kernels;
use crate::transform::{hadamard, quant, scale, scan};

#[derive(Clone, Debug)]
pub struct Intra16x16 {
    pub mode: u8,
    /// Intra16x16DCLevel in zig-zag order.
    pub dc_levels: [i32; 16],
    /// AC levels per luma4x4BlkIdx, zig-zag order, entry 0 zero.
    pub ac_levels: [[i32; 16]; 16],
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
    let mut ac = [[0i32; 16]; 16];
    let mut dc = [0i32; 16];
    let q = quant::quant4(qp, quant::DeadZone::Intra, max_level);
    for quad in 0..4 {
        let at = 8 * (quad / 2) * 16 + 8 * (quad % 2);
        let (levels, w00) = (k.sub_quant8x8)(&src[at..], 16, &pred[at..], 16, &q);
        for b in 0..4 {
            let (bx, by) = (2 * (quad % 2) + b % 2, 2 * (quad / 2) + b / 2);
            ac[4 * quad + b] = levels[b];
            // The DC coefficients go through the luma DC transform instead.
            ac[4 * quad + b][0] = 0;
            dc[4 * by + bx] = w00[b];
        }
    }
    let dc_levels = quant::quant_luma_dc(&hadamard::forward_luma_dc(&dc), qp, max_level);
    let dc_scaled = scale::luma_dc(&hadamard::inverse_luma_dc(&dc_levels), qp);
    let mut recon = [0u8; 256];
    for (raster, &dc_value) in dc_scaled.iter().enumerate() {
        let (bx, by) = (4 * (raster % 4), 4 * (raster / 4));
        let blk = block_at(raster % 4, raster / 4);
        let mut c = ac[blk];
        c[0] = dc_value;
        put4(
            &mut recon,
            16,
            bx,
            by,
            &reconstruct(&c, qp, true, &take4(&pred, 16, bx, by)),
        );
    }
    Intra16x16 {
        mode,
        dc_levels: scan::scan(&dc_levels),
        ac_levels: ac.map(|l| to_scan(&l)),
        recon,
    }
}
