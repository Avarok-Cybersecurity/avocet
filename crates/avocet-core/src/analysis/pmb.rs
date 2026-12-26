//! Mode decision for one macroblock of a P picture: P_Skip when its prediction leaves nothing
//! to code, otherwise the cheapest of the searched partitionings and Intra, then the residual.

use super::cost::{I16X16_MB_BITS, lambda};
use super::decide::{AnalysisParams, analyse_mb_with};
use super::decision::{InterPred, LumaMode, MbDecision, MbOutcome, MbPixels, SourceMb};
use super::inter_code::{self, InterCoded};
use super::luma16;
use super::motion::{Candidate, InterParams, MbSearch};
use super::neighbours::Neighbours;
use crate::frame::RefPicture;
use crate::inter::chroma_mc::predict_chroma;
use crate::inter::interp::predict_luma;
use crate::inter::mvpred::MotionNb;
use crate::inter::skip::skip_mv;
use crate::inter::weight::{PredWeights, weigh};
use crate::inter::{Area, Mv, Partition};
use crate::kernels::Kernels;
use crate::transform::quant::{DeadZone, dc_threshold};
use crate::transform::scale::chroma_qp;

/// Bits of mb_type for each partitioning (ue(0..=3), plus four sub_mb_type for P8x8).
const PART_BITS: [(Partition, u32); 4] = [
    (Partition::P16x16, 1),
    (Partition::P16x8, 3),
    (Partition::P8x16, 3),
    (Partition::P8x8, 7),
];
/// An intra macroblock in a P slice adds the mb_type offset of 5 (ue(v) grows by about 4).
const INTRA_IN_P_BITS: u32 = I16X16_MB_BITS + 4;

/// The prediction of a whole macroblock at luma (x0, y0), partition by partition, with the
/// explicit weights `wp` applied to the partitions that predict from RefPicList0[0] (8-274).
pub fn predict_mb(
    refs: &[&RefPicture],
    wp: &PredWeights,
    x0: isize,
    y0: isize,
    p: &InterPred,
    k: &Kernels,
) -> MbPixels {
    let mut out = MbPixels {
        y: [0; 256],
        cb: [0; 64],
        cr: [0; 64],
    };
    for idx in 0..p.part.count() {
        let r = p.part.rect(idx);
        let pic = refs[usize::from(p.ref_idx[idx])];
        let (px, py, w, h) = (4 * r.x, 4 * r.y, 4 * r.w, 4 * r.h);
        let mv = p.mv[idx];
        let luma = Area {
            x: x0 + px as isize,
            y: y0 + py as isize,
            w,
            h,
        };
        predict_luma(pic, luma, mv, &mut out.y[py * 16 + px..], 16, k);
        let chroma = Area {
            x: luma.x / 2,
            y: luma.y / 2,
            w: w / 2,
            h: h / 2,
        };
        let at = (py / 2) * 8 + px / 2;
        predict_chroma(&pic.cb, chroma, mv, &mut out.cb[at..], 8, k);
        predict_chroma(&pic.cr, chroma, mv, &mut out.cr[at..], 8, k);
        if p.ref_idx[idx] == 0 {
            if let Some(l) = wp.luma {
                weigh(&mut out.y[py * 16 + px..], 16, w, h, wp.luma_log2_denom, l);
            }
            if let Some([cb, cr]) = wp.chroma {
                weigh(&mut out.cb[at..], 8, w / 2, h / 2, wp.chroma_log2_denom, cb);
                weigh(&mut out.cr[at..], 8, w / 2, h / 2, wp.chroma_log2_denom, cr);
            }
        }
    }
    out
}

fn skip_pred(mv: Mv) -> InterPred {
    InterPred {
        part: Partition::P16x16,
        ref_idx: [0; 4],
        mv: [mv; 4],
        mvd: [Mv::ZERO; 4],
    }
}

pub(super) fn outcome(luma_mode: LumaMode, qp: u8, coded: InterCoded) -> MbOutcome {
    MbOutcome {
        decision: MbDecision {
            luma_mode,
            chroma_mode: 0,
            qp,
            luma_dc: [0; 16],
            luma: coded.luma,
            chroma_dc: coded.chroma.dc_levels,
            chroma_ac: coded.chroma.ac_levels,
            counts: coded.counts,
        },
        recon: coded.recon,
    }
}

pub fn analyse_p_mb(
    nb: &Neighbours,
    mnb: &MotionNb,
    src: &SourceMb,
    ip: &InterParams,
    ap: &AnalysisParams,
) -> MbOutcome {
    let ctx = &nb.ctx;
    let (qp, lam) = (ctx.qp, lambda(ctx.qp));
    let qpc = chroma_qp(qp, ap.chroma_qp_offset);
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let skip = skip_mv(mnb);
    // A 16x16 residual with a smaller SAD may quantise to nothing; with a larger one some
    // block's DC survives.
    let skip_bound = 16 * dc_threshold(qp, DeadZone::Inter);
    if ip.motion.early_skip {
        let pred = predict_mb(ip.refs, &ip.weights, x0, y0, &skip_pred(skip), &ap.kernels);
        if ap.kernels.sad16(&src.y, 16, &pred.y, 16, 16) < skip_bound
            && inter_code::codes_nothing(src, &pred, qp, qpc, ap)
        {
            return outcome(LumaMode::PSkip { mv: skip }, qp, InterCoded::nothing(pred));
        }
    }
    let search = MbSearch {
        src: &src.y,
        x0,
        y0,
        nb: mnb,
        ip,
        lambda: lam,
        k: &ap.kernels,
    };
    let c16 = search.best_16x16(skip);
    let mut best: Candidate = Candidate {
        pred: c16.pred,
        cost: c16.cost + lam * PART_BITS[0].1,
    };
    if ip.motion.partitions {
        let (r, seed) = (usize::from(c16.pred.ref_idx[0]), c16.pred.mv[0]);
        for &(part, bits) in &PART_BITS[1..] {
            let c = search.partitioned(part, r, seed);
            if c.cost + lam * bits < best.cost {
                best = Candidate {
                    pred: c.pred,
                    cost: c.cost + lam * bits,
                };
            }
        }
    }
    // Intra is tried only where inter prediction leaves a residual that would survive
    // quantisation; below that, intra cannot win (a heuristic, not normative).
    if best.cost > skip_bound {
        let i16 = luma16::choose(nb, &src.y, &ap.kernels);
        if i16.1 + lam * INTRA_IN_P_BITS < best.cost {
            return analyse_mb_with(nb, src, ap, i16);
        }
    }
    let pred = predict_mb(ip.refs, &ip.weights, x0, y0, &best.pred, &ap.kernels);
    let coded = inter_code::code(src, &pred, qp, qpc, ap);
    let p = best.pred;
    if p.part == Partition::P16x16 && p.ref_idx[0] == 0 && p.mv[0] == skip && coded.is_empty() {
        return outcome(LumaMode::PSkip { mv: skip }, qp, coded);
    }
    outcome(LumaMode::Inter(p), qp, coded)
}
