//! The chroma residual of a macroblock with the levels that cost least: the AC levels, and the
//! DC levels, are kept only where they gain more than the flags that announce them cost.

use super::Rd;
use super::block::{block, chroma_lambda};
use super::trellis::STEP;
use crate::analysis::block::{add_dc, add16, residual, take4};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::state::{MbPixels, MbState};
use crate::entropy::BlockCat;
use crate::entropy::cabac::ctxinc;
use crate::entropy::cabac::elements::CBP_CHROMA;
use crate::transform::quant::{DeadZone, MF, quant4x4_params};
use crate::transform::scale::chroma_dc;
use crate::transform::{dct4, hadamard};

/// Codes `src` against the prediction in `out.recon`.
pub fn code(rd: &Rd, src: &MbPixels, qp: u8, qpc: u8, ap: &AnalysisParams, out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let (mf, _, qbits) = quant4x4_params(qpc, DeadZone::Inter);
    let shift = qbits - STEP.ilog2();
    let lam = chroma_lambda(qp, qpc);
    let mut syn = rd.syntax(head);
    let (mut dc_map, mut ac_map) = ([0u8; 2], [0u16; 8]);
    let (mut dc_gain, mut ac_gain, mut dc_flags, mut ac_flags) = (0, 0, 0, 0);
    for (c, (s, p)) in [(&src.cb, &recon.cb), (&src.cr, &recon.cr)].into_iter().enumerate() {
        let comp = c as u8;
        let w: [[i32; 16]; 4] = core::array::from_fn(|b| {
            let (x, y) = (4 * (b % 2), 4 * (b / 2));
            dct4::forward4x4(&residual(&take4(s, 8, x, y), &take4(p, 8, x, y)))
        });
        let dc = hadamard::chroma_dc(&core::array::from_fn(|b| w[b][0]));
        let quant = (&[MF[usize::from(qpc % 6)][0] as u32; 4][..], shift + 1);
        let (d, empty) = block::<4>(
            rd,
            rd.rates().chroma_dc(rd.meter()),
            BlockCat::ChromaDc { comp },
            0,
            &syn,
            &dc,
            quant,
            lam,
            ap.max_level,
            &mut levels.chroma_dc[c],
        );
        dc_map[c] = d.map as u8;
        (dc_gain, dc_flags) = (dc_gain + d.gain, dc_flags + empty);
        for b in 0..4 {
            let quant = (&mf[..], shift);
            let (a, empty) = block::<15>(
                rd,
                rd.rates().chroma_ac(rd.meter()),
                BlockCat::ChromaAc { comp },
                b as u8,
                &syn,
                &w[b],
                quant,
                lam,
                ap.max_level,
                &mut levels.chroma[4 * c + b],
            );
            ac_map[4 * c + b] = a.map as u16;
            syn.chroma_coded(c, b, a.map.count_ones() as u8);
            (ac_gain, ac_flags) = (ac_gain + a.gain, ac_flags + empty);
        }
    }
    let bin = |n: usize, v: bool| rd.meter().cost(CBP_CHROMA + ctxinc::cbp_chroma(&syn, n), v);
    let worth = |gain: u64, bits: u32| gain > u64::from(lam) * u64::from(bits);
    let with_dc = bin(0, true) + bin(1, false) + dc_flags;
    let with_ac = bin(0, true) + bin(1, true) + dc_flags + ac_flags;
    let without = bin(0, false);
    if !worth(ac_gain, with_ac.saturating_sub(with_dc)) || !worth(ac_gain + dc_gain, with_ac.saturating_sub(without)) {
        ac_map = [0; 8];
        if !worth(dc_gain, with_dc.saturating_sub(without)) {
            dc_map = [0; 2];
        }
    }
    (head.map.chroma, head.map.chroma_dc) = (ac_map, dc_map);
    for (c, recon) in [&mut recon.cb, &mut recon.cr].into_iter().enumerate() {
        if dc_map[c] == 0 && ac_map[4 * c..4 * c + 4] == [0; 4] {
            continue;
        }
        let l = levels.chroma_dc[c].map(i32::from);
        let l = core::array::from_fn(|k| if dc_map[c] >> k & 1 != 0 { l[k] } else { 0 });
        let dc = chroma_dc(&hadamard::chroma_dc(&l), qpc);
        for (blk, &dc) in dc.iter().enumerate() {
            let at = 8 * 4 * (blk / 2) + 4 * (blk % 2);
            if ac_map[4 * c + blk] != 0 {
                add16(
                    &ap.kernels,
                    &mut recon[at..],
                    8,
                    &levels.chroma[4 * c + blk],
                    qpc,
                    Some(dc),
                );
            } else {
                add_dc(&mut recon[at..], 8, dc);
            }
        }
    }
}
