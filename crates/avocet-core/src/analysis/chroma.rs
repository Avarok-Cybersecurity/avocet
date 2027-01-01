//! Chroma: one mode for both components chosen by SATD, then per component four 4x4 AC
//! blocks plus the 2x2 DC transform (8.3.4, 8.5.4, 8.5.11).

use super::block::{add_dc, add16};
use super::cost::chroma_mode_bits;
use super::decide::AnalysisParams;
use super::inter_code::chroma_ac_kept;
use super::neighbours::Neighbours;
use super::state::{Levels, MbState, level16};
use crate::intra::chroma::{self, EdgeC};
use crate::kernels::Kernels;
use crate::params::Metric;
use crate::transform::quant::DeadZone;
use crate::transform::quant16::quant16;
use crate::transform::scan::{bits, significant};
use crate::transform::{hadamard, quant, scale};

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

pub fn choose(nb: &Neighbours, src: [&[u8; 64]; 2], lambda: u32, metric: Metric, k: &Kernels) -> u8 {
    let e = [edges(nb, 0), edges(nb, 1)];
    (0..4)
        .filter(|&m| chroma::allowed(m, &e[0]))
        .min_by_key(|&m| {
            let d: u32 = (0..2)
                .map(|c| k.distortion_n(metric, src[c], &chroma::predict(m, &e[c]), 8))
                .sum();
            d + lambda * chroma_mode_bits(m)
        })
        .expect("intra chroma DC is always allowed")
}

/// How both components are quantised.
#[derive(Clone, Copy, Debug)]
pub struct ChromaQuant<'a> {
    pub qpc: u8,
    /// Largest DC level magnitude the entropy coder can represent.
    pub max_level: i32,
    pub dz: DeadZone,
    /// A component whose residual energy (sum of squared differences) is below this codes
    /// nothing (0: no limit).
    pub limit: u32,
    pub kernels: &'a Kernels,
}

impl<'a> ChromaQuant<'a> {
    pub fn new(qpc: u8, ap: &'a AnalysisParams, (dz, limit): (DeadZone, u32)) -> ChromaQuant<'a> {
        ChromaQuant {
            qpc,
            max_level: ap.max_level,
            dz,
            limit,
            kernels: &ap.kernels,
        }
    }

    /// Both components' levels against their predictions, into `levels.chroma` (entry 0 of
    /// each block is its DC coefficient, not a level) and `levels.chroma_dc`; returns which
    /// blocks have AC levels worth coding. A component below the energy limit has none and
    /// DC levels 0; when both are, nothing is transformed.
    fn levels(&self, src: [&[u8; 64]; 2], preds: [&[u8; 64]; 2], levels: &mut Levels) -> u16 {
        let isa = self.kernels.isa();
        isa.run(
            #[inline(always)]
            || self.levels_wide(src, preds, levels),
        )
    }

    /// `levels`, compiled for the ISA (`Isa::run`).
    #[inline(always)]
    fn levels_wide(&self, src: [&[u8; 64]; 2], preds: [&[u8; 64]; 2], levels: &mut Levels) -> u16 {
        let gated = [0, 1].map(|c| self.limit > 0 && energy(src[c], preds[c]) < self.limit);
        if gated == [true, true] {
            levels.chroma_dc = [[0; 4]; 2];
            return 0;
        }
        let ac = &mut levels.chroma;
        let mask = self.kernels.quant_chroma(ac, src, preds, quant16(self.qpc, self.dz));
        for (c, dc) in levels.chroma_dc.iter_mut().enumerate() {
            let w = [0, 1, 2, 3].map(|b| i32::from(ac[4 * c + b][0]));
            *dc = quant::quant_chroma_dc_dz(&hadamard::chroma_dc(&w), self.qpc, self.max_level, self.dz).map(level16);
        }
        let mut kept = match self.dz {
            DeadZone::Intra => mask.nonzero,
            DeadZone::Inter => chroma_ac_kept(ac, mask, 0) | chroma_ac_kept(ac, mask, 1),
        };
        for c in (0..2).filter(|&c| gated[c]) {
            kept &= !(0xF << (4 * c));
            levels.chroma_dc[c] = [0; 4];
        }
        kept
    }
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

/// Codes both components predicted with intra_chroma_pred_mode `mode` (`encode_pred`).
pub fn encode(nb: &Neighbours, src: [&[u8; 64]; 2], mode: u8, q: &ChromaQuant, out: &mut MbState) {
    out.recon.cb = chroma::predict(mode, &edges(nb, 0));
    out.recon.cr = chroma::predict(mode, &edges(nb, 1));
    encode_pred(src, q, out);
}

/// Whether both components code no level at all against the given predictions (the
/// levels `encode_pred` would produce are all zero); `levels` is overwritten.
pub fn codes_nothing(src: [&[u8; 64]; 2], preds: [&[u8; 64]; 2], q: &ChromaQuant, levels: &mut Levels) -> bool {
    q.levels(src, preds, levels) == 0 && levels.chroma_dc == [[0; 4]; 2]
}

/// Codes both components against the predictions that `out`'s constructed samples hold, into
/// `out`: levels, the map's chroma fields and, in the predictions' place, the samples.
pub fn encode_pred(src: [&[u8; 64]; 2], q: &ChromaQuant, out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let kept = q.levels(src, [&recon.cb, &recon.cr], levels);
    let map = &mut head.map;
    map.chroma = [0; 8];
    for blk in bits(kept) {
        // Entry 0 of the block is its DC coefficient, coded in `chroma_dc`.
        map.chroma[blk] = significant(&levels.chroma[blk]) & !1;
    }
    for (c, recon) in [&mut recon.cb, &mut recon.cr].into_iter().enumerate() {
        let dc = levels.chroma_dc[c];
        map.chroma_dc[c] = (0..4).fold(0, |m, k| m | u8::from(dc[k] != 0) << k);
        let kept = kept >> (4 * c) & 0xF;
        if kept == 0 && dc == [0; 4] {
            continue;
        }
        let dc = scale::chroma_dc(&hadamard::chroma_dc(&dc.map(i32::from)), q.qpc);
        for (blk, &dc) in dc.iter().enumerate() {
            let at = 8 * 4 * (blk / 2) + 4 * (blk % 2);
            if kept >> blk & 1 != 0 {
                add16(
                    q.kernels,
                    &mut recon[at..],
                    8,
                    &levels.chroma[4 * c + blk],
                    q.qpc,
                    Some(dc),
                );
            } else {
                add_dc(&mut recon[at..], 8, dc);
            }
        }
    }
}
