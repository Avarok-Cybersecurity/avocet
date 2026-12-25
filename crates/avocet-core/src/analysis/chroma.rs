//! Chroma: one mode for both components chosen by SATD, then per component four 4x4 AC
//! blocks plus the 2x2 DC transform (8.3.4, 8.5.4, 8.5.11).

use super::block::{reconstruct_dc, reconstruct16};
use super::cost::chroma_mode_bits;
use super::inter_code::chroma_ac_kept;
use super::neighbours::Neighbours;
use crate::intra::chroma::{self, EdgeC};
use crate::kernels::Kernels;
use crate::transform::quant::DeadZone;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, scan_into, significant};
use crate::transform::{hadamard, quant, scale};

#[derive(Clone, Debug)]
pub struct Chroma {
    pub mode: u8,
    /// ChromaDCLevel per component, raster order c00 c01 c10 c11 (8-304).
    pub dc_levels: [[i32; 4]; 2],
    /// AC levels per component and chroma4x4BlkIdx, zig-zag order, entry 0 zero.
    pub ac_levels: [[[i32; 16]; 4]; 2],
    /// TotalCoeff of each of `ac_levels`' lists.
    pub ac_counts: [[u8; 4]; 2],
    pub recon: [[u8; 64]; 2],
}

impl Chroma {
    /// Whether each component's ChromaDCLevel has a level.
    pub fn dc_coded(&self) -> [bool; 2] {
        self.dc_levels.map(|dc| dc != [0; 4])
    }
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
    let mut out = encode_pred(src, [&pred[0], &pred[1]], qpc, max_level, DeadZone::Intra, k);
    out.mode = mode;
    out
}

/// Both components' levels against their predictions, in 16 bits.
struct Levels {
    /// ChromaDCLevel per component (raster).
    dc: [[i32; 4]; 2],
    /// The blocks in raster order, Cb's then Cr's; entry 0 of each is not a level.
    ac: [[i16; 16]; 8],
    /// Which blocks of `ac` are coded.
    kept: u16,
}

fn levels(src: [&[u8; 64]; 2], preds: [&[u8; 64]; 2], qpc: u8, max_level: i32, dz: DeadZone, k: &Kernels) -> Levels {
    let mut ac = [[0i16; 16]; 8];
    let mask = k.quant_chroma(&mut ac, src, preds, quant16(qpc, dz));
    let kept = match dz {
        DeadZone::Intra => mask.nonzero,
        DeadZone::Inter => chroma_ac_kept(&ac, mask, 0) | chroma_ac_kept(&ac, mask, 1),
    };
    let dc = [0, 4].map(|at| {
        let w = [0, 1, 2, 3].map(|b| i32::from(ac[at + b][0]));
        quant::quant_chroma_dc_dz(&hadamard::chroma_dc(&w), qpc, max_level, dz)
    });
    Levels { dc, ac, kept }
}

/// Whether both components code no level at all against the given predictions (the
/// levels `encode_pred` would produce are all zero).
pub fn codes_nothing(
    src: [&[u8; 64]; 2],
    preds: [&[u8; 64]; 2],
    qpc: u8,
    max_level: i32,
    dz: DeadZone,
    k: &Kernels,
) -> bool {
    let l = levels(src, preds, qpc, max_level, dz, k);
    l.kept == 0 && l.dc == [[0; 4]; 2]
}

/// Codes both components against the given predictions; `mode` is left 0.
pub fn encode_pred(
    src: [&[u8; 64]; 2],
    preds: [&[u8; 64]; 2],
    qpc: u8,
    max_level: i32,
    dz: DeadZone,
    k: &Kernels,
) -> Chroma {
    let l = levels(src, preds, qpc, max_level, dz, k);
    let mut out = Chroma {
        mode: 0,
        dc_levels: l.dc,
        ac_levels: [[[0; 16]; 4]; 2],
        ac_counts: [[0; 4]; 2],
        recon: preds.map(|p| *p),
    };
    for blk in bits(l.kept) {
        // Entry 0 of the block is its DC coefficient, coded in `dc`.
        let sig = significant(&l.ac[blk]) & !1;
        scan_into(&mut out.ac_levels[blk / 4][blk % 4], &l.ac[blk], sig);
        out.ac_counts[blk / 4][blk % 4] = sig.count_ones() as u8;
    }
    for c in 0..2 {
        let kept = l.kept >> (4 * c) & 0xF;
        if kept == 0 && l.dc[c] == [0; 4] {
            continue;
        }
        let dc = scale::chroma_dc(&hadamard::chroma_dc(&l.dc[c]), qpc);
        for (blk, &dc) in dc.iter().enumerate() {
            let at = 8 * 4 * (blk / 2) + 4 * (blk % 2);
            let (dst, pred) = (&mut out.recon[c][at..], &preds[c][at..]);
            if kept >> blk & 1 != 0 {
                reconstruct16(k, dst, pred, 8, &l.ac[4 * c + blk], qpc, Some(dc));
            } else {
                reconstruct_dc(dst, pred, 8, dc);
            }
        }
    }
    out
}
