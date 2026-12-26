//! Mode decision for one macroblock of a P picture: P_Skip when its prediction leaves nothing
//! to code, otherwise the cheapest of the searched partitionings and Intra, then the residual.

use super::cost::{I16X16_MB_BITS, lambda};
use super::decide::{AnalysisParams, analyse_mb_with};
use super::decision::{InterPred, LumaMode, MbHead};
use super::inter_code;
use super::luma16;
use super::motion::{Candidate, InterParams, MbSearch};
use super::neighbours::Neighbours;
use super::state::{LevelMap, MbPixels, MbState, SourceMb};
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
/// explicit weights `wp` applied to the partitions that predict from RefPicList0[0] (8-274),
/// into `out`.
pub fn predict_mb(
    refs: &[&RefPicture],
    wp: &PredWeights,
    x0: isize,
    y0: isize,
    p: &InterPred,
    k: &Kernels,
    out: &mut MbPixels,
) {
    predict_mb_luma(refs, wp, x0, y0, p, k, out);
    predict_mb_chroma(refs, wp, x0, y0, p, k, out);
}

/// Partition `idx` of `p` at luma (x0, y0): its luma area and its offset (px, py) in the
/// macroblock.
fn part_area(p: &InterPred, idx: usize, x0: isize, y0: isize) -> (Area, usize, usize) {
    let r = p.part.rect(idx);
    let (px, py, w, h) = (4 * r.x, 4 * r.y, 4 * r.w, 4 * r.h);
    let area = Area {
        x: x0 + px as isize,
        y: y0 + py as isize,
        w,
        h,
    };
    (area, px, py)
}

/// The luma samples of [`predict_mb`] alone.
fn predict_mb_luma(
    refs: &[&RefPicture],
    wp: &PredWeights,
    x0: isize,
    y0: isize,
    p: &InterPred,
    k: &Kernels,
    out: &mut MbPixels,
) {
    for idx in 0..p.part.count() {
        let (luma, px, py) = part_area(p, idx, x0, y0);
        let pic = refs[usize::from(p.ref_idx[idx])];
        predict_luma(pic, luma, p.mv[idx], &mut out.y[py * 16 + px..], 16, k);
        if let (0, Some(l)) = (p.ref_idx[idx], wp.luma) {
            weigh(&mut out.y[py * 16 + px..], 16, luma.w, luma.h, wp.luma_log2_denom, l);
        }
    }
}

/// The chroma samples of [`predict_mb`] alone.
fn predict_mb_chroma(
    refs: &[&RefPicture],
    wp: &PredWeights,
    x0: isize,
    y0: isize,
    p: &InterPred,
    k: &Kernels,
    out: &mut MbPixels,
) {
    for idx in 0..p.part.count() {
        let (luma, px, py) = part_area(p, idx, x0, y0);
        let pic = refs[usize::from(p.ref_idx[idx])];
        let (mv, w, h) = (p.mv[idx], luma.w / 2, luma.h / 2);
        let chroma = Area {
            x: luma.x / 2,
            y: luma.y / 2,
            w,
            h,
        };
        let at = (py / 2) * 8 + px / 2;
        predict_chroma(&pic.cb, chroma, mv, &mut out.cb[at..], 8, k);
        predict_chroma(&pic.cr, chroma, mv, &mut out.cr[at..], 8, k);
        if let (0, Some([cb, cr])) = (p.ref_idx[idx], wp.chroma) {
            weigh(&mut out.cb[at..], 8, w, h, wp.chroma_log2_denom, cb);
            weigh(&mut out.cr[at..], 8, w, h, wp.chroma_log2_denom, cr);
        }
    }
}

/// Whether `a` and `b` predict the same samples: the coded differences do not matter.
fn same_prediction(a: &InterPred, b: &InterPred) -> bool {
    let n = a.part.count();
    a.part == b.part && a.ref_idx[..n] == b.ref_idx[..n] && a.mv[..n] == b.mv[..n]
}

fn skip_pred(mv: Mv) -> InterPred {
    InterPred {
        part: Partition::P16x16,
        ref_idx: [0; 4],
        mv: [mv; 4],
        mvd: [Mv::ZERO; 4],
    }
}

/// Names `out`'s macroblock, whose map is in place: an inter one has no chroma mode.
pub(super) fn head(luma_mode: LumaMode, qp: u8, map: LevelMap, out: &mut MbState) {
    out.head = MbHead {
        luma_mode,
        chroma_mode: 0,
        qp,
        map,
    };
}

pub fn analyse_p_mb(
    nb: &Neighbours,
    mnb: &MotionNb,
    src: &SourceMb,
    ip: &InterParams,
    ap: &AnalysisParams,
    out: &mut MbState,
) {
    let ctx = &nb.ctx;
    let (qp, lam) = (ctx.qp, lambda(ctx.qp));
    let qpc = chroma_qp(qp, ap.chroma_qp_offset);
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let skip = skip_mv(mnb);
    // A 16x16 residual with a smaller SAD may quantise to nothing; with a larger one some
    // block's DC survives.
    let skip_bound = 16 * dc_threshold(qp, DeadZone::Inter);
    // The skip probe's prediction, kept for the final one when the decision lands on it;
    // its chroma is predicted only once the luma could permit a skip.
    let (sp, k) = (skip_pred(skip), &ap.kernels);
    let mut probe: Option<(MbPixels, bool)> = None;
    if ip.motion.early_skip {
        let mut pred = MbPixels::ZERO;
        predict_mb_luma(ip.refs, &ip.weights, x0, y0, &sp, k, &mut pred);
        let luma_permits = k.sad16(&src.y, 16, &pred.y, 16, 16) < skip_bound;
        if luma_permits {
            predict_mb_chroma(ip.refs, &ip.weights, x0, y0, &sp, k, &mut pred);
            if inter_code::codes_nothing(src, &pred, qp, qpc, ap, &mut out.levels) {
                out.recon = pred;
                return head(LumaMode::PSkip { mv: skip }, qp, LevelMap::default(), out);
            }
        }
        probe = Some((pred, luma_permits));
    }
    let search = MbSearch {
        src: &src.y,
        x0,
        y0,
        nb: mnb,
        ip,
        lambda: lam,
        metric: ap.metric,
        k,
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
        let i16 = luma16::choose(nb, &src.y, ap.metric, k);
        if i16.1 + lam * INTRA_IN_P_BITS < best.cost {
            return analyse_mb_with(nb, src, &ap.in_inter_picture(), i16, out);
        }
    }
    let p = best.pred;
    let pred = match probe {
        Some((pred, true)) if same_prediction(&p, &sp) => pred,
        Some((mut pred, false)) if same_prediction(&p, &sp) => {
            predict_mb_chroma(ip.refs, &ip.weights, x0, y0, &p, k, &mut pred);
            pred
        }
        _ => {
            let mut pred = MbPixels::ZERO;
            predict_mb(ip.refs, &ip.weights, x0, y0, &p, k, &mut pred);
            pred
        }
    };
    inter_code::code(src, &pred, qp, qpc, ap, out);
    let map = out.head.map;
    if p.part == Partition::P16x16 && p.ref_idx[0] == 0 && p.mv[0] == skip && map.is_empty() {
        return head(LumaMode::PSkip { mv: skip }, qp, map, out);
    }
    head(LumaMode::Inter(p), qp, map, out);
}
