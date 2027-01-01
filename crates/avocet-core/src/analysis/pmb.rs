//! Mode decision for one macroblock of a P picture: P_Skip when its prediction leaves nothing
//! to code, otherwise the cheapest of the searched partitionings and Intra, then the residual.

use super::cost::{I16X16_MB_BITS, lambda};
use super::ctx::MbCtx;
use super::decide::{AnalysisParams, analyse_mb_with, inter_transform};
use super::decision::{LumaMode, MbHead};
use super::inter_code;
use super::luma16;
use super::motion::{Candidate, InterParams, MbSearch};
use super::neighbours::Neighbours;
use super::p_pred::{luma_in_place, predict_mb_chroma, predict_mb_luma, same_prediction, skip_pred};
use super::rd::{self, Rd};
use super::state::{LevelMap, MbState, SourceMb};
use crate::inter::Partition;
use crate::inter::mvpred::MotionNb;
use crate::inter::skip::skip_mv;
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
pub(super) const INTRA_IN_P_BITS: u32 = I16X16_MB_BITS + 4;

/// Which samples of the skip probe's prediction the macroblock's constructed samples hold.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Nothing,
    Luma,
    All,
}

/// Names `out`'s macroblock, whose map is in place: an inter one has no chroma mode.
pub(super) fn head(luma_mode: LumaMode, qp: u8, map: LevelMap, inter_8x8: bool, out: &mut MbState) {
    out.head = MbHead {
        luma_mode,
        chroma_mode: 0,
        qp,
        map,
        inter_8x8,
    };
}

/// `edges` gathers the macroblock's intra neighbours, which only an intra trial reads: most
/// macroblocks are decided without one.
#[allow(clippy::too_many_arguments)]
pub fn analyse_p_mb(
    ctx: &MbCtx,
    edges: impl FnOnce() -> Neighbours,
    mnb: &MotionNb,
    src: &SourceMb,
    ip: &InterParams,
    ap: &AnalysisParams,
    rd: Option<&Rd>,
    out: &mut MbState,
) {
    let (qp, lam) = (ctx.qp, lambda(ctx.qp));
    let qpc = chroma_qp(qp, ap.chroma_qp_offset);
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let skip = skip_mv(mnb);
    // A 16x16 residual with a smaller SAD may quantise to nothing; with a larger one some
    // block's DC survives.
    let skip_bound = 16 * dc_threshold(qp, DeadZone::Inter);
    // The skip probe reads its luma where it lies in the reference if it can, and predicts
    // into `out.recon` only what a skip needs: the final prediction keeps it when the
    // decision lands on it.
    let (sp, k) = (skip_pred(skip), &ap.kernels);
    let mut held = Held::Nothing;
    let mut still = false;
    if ip.motion.early_skip {
        let sad = if let Some((pred, stride)) = luma_in_place(ip.refs, &ip.weights, (x0, y0), skip) {
            k.sad16(&src.y, 16, pred, stride, 16)
        } else {
            predict_mb_luma(ip.refs, &ip.weights, x0, y0, &sp, k, &mut out.recon);
            held = Held::Luma;
            k.sad16(&src.y, 16, &out.recon.y, 16, 16)
        };
        if sad < skip_bound {
            if held == Held::Nothing {
                predict_mb_luma(ip.refs, &ip.weights, x0, y0, &sp, k, &mut out.recon);
            }
            predict_mb_chroma(ip.refs, &ip.weights, x0, y0, &sp, k, &mut out.recon);
            held = Held::All;
            still = inter_code::codes_nothing(src, &out.recon, qp, qpc, ap, &mut out.levels);
            if still && rd.is_none_or(|rd| rd.settled(src, &out.recon, qp)) {
                return head(LumaMode::PSkip { mv: skip }, qp, LevelMap::default(), false, out);
            }
        }
    }
    let search = MbSearch {
        src: &src.y,
        addr: ctx.addr,
        x0,
        y0,
        nb: mnb,
        ip,
        lambda: lam,
        metric: ap.metric,
        k,
    };
    // Beside a skip that codes nothing, only the nearest reference's 16x16 is looked at.
    let skipped = still.then(|| k.distortion_n(ap.metric, &src.y, &out.recon.y, 16));
    let c16 = match (skipped, rd) {
        (Some(cost), Some(rd)) => search.best_16x16_in(1, skip, rd.refined_beside(cost)),
        _ => search.best_16x16(skip),
    };
    let mut best: Candidate = Candidate {
        pred: c16.pred,
        cost: c16.cost + lam * PART_BITS[0].1,
    };
    if skipped.is_some_and(|cost| cost <= best.cost) {
        return head(LumaMode::PSkip { mv: skip }, qp, LevelMap::default(), false, out);
    }
    let mut tried = [Some(best), None, None, None];
    // Where 16x16 leaves nothing to code, finer motion has little to gain.
    let whole = rd.is_some() && !still && {
        predict_mb_luma(ip.refs, &ip.weights, x0, y0, &best.pred, k, &mut out.recon);
        predict_mb_chroma(ip.refs, &ip.weights, x0, y0, &best.pred, k, &mut out.recon);
        inter_code::codes_nothing(src, &out.recon, qp, qpc, ap, &mut out.levels)
    };
    if ip.motion.partitions && !still && !whole {
        let (r, seed) = (usize::from(c16.pred.ref_idx[0]), c16.pred.mv[0]);
        // Quarters first: where they cost clearly more than the whole, halves do not pay.
        let order = if ip.motion.every_half { [1, 2, 3] } else { [3, 2, 1] };
        for i in order {
            let (part, bits) = PART_BITS[i];
            let c = search.partitioned(part, r, seed);
            let c = Candidate {
                pred: c.pred,
                cost: c.cost + lam * bits,
            };
            tried[i] = Some(c);
            let clearly_more = u64::from(c.cost) * 32 > u64::from(best.cost) * 33;
            if c.cost < best.cost {
                best = c;
            }
            if part == Partition::P8x8 && clearly_more {
                break;
            }
        }
    }
    if let Some(rd) = rd {
        // The samples constructed so far are the skip's where it codes nothing, else the
        // 16x16 prediction that `whole` looked at.
        let holds = if still { rd::p::Held::Skip } else { rd::p::Held::First };
        return rd::p::decide(rd, ctx, edges, src, ap, sp, (&tried, best.cost), &search, holds, out);
    }
    // Intra is tried only where inter prediction leaves a residual that would survive
    // quantisation; below that, intra cannot win (a heuristic, not normative).
    if best.cost > skip_bound {
        let nb = edges();
        let i16 = luma16::choose(&nb, &src.y, ap.metric, k);
        if i16.1 + lam * INTRA_IN_P_BITS < best.cost {
            return analyse_mb_with(&nb, src, &ap.in_inter_picture(), i16, out);
        }
    }
    let p = best.pred;
    if !same_prediction(&p, &sp) {
        held = Held::Nothing;
    }
    if held == Held::Nothing {
        predict_mb_luma(ip.refs, &ip.weights, x0, y0, &p, k, &mut out.recon);
    }
    if held != Held::All {
        predict_mb_chroma(ip.refs, &ip.weights, x0, y0, &p, k, &mut out.recon);
    }
    let mode = LumaMode::Inter(p);
    inter_code::code(src, qp, qpc, ap, inter_transform(&mode, src, qp, ap, out), out);
    let (map, t8) = (out.head.map, out.head.inter_8x8);
    if p.part == Partition::P16x16 && p.ref_idx[0] == 0 && p.mv[0] == skip && map.is_empty() {
        return head(LumaMode::PSkip { mv: skip }, qp, map, t8, out);
    }
    head(mode, qp, map, t8, out);
}
