//! Mode decision for one macroblock of a P picture: P_Skip when its prediction leaves nothing
//! to code, otherwise the cheapest of the searched partitionings and Intra, then the residual.

use super::cost::{I16X16_MB_BITS, lambda};
use super::decide::{AnalysisParams, analyse_mb_with, inter_transforms};
use super::decision::{InterPred, LumaMode, MbHead, TransformSize};
use super::inter_code;
use super::luma16;
use super::motion::{Candidate, InterParams, MbSearch};
use super::neighbours::Neighbours;
use super::state::{LevelMap, MbPixels, MbState, SourceMb};
use crate::frame::RefPicture;
use crate::inter::chroma_mc::predict_chroma;
use crate::inter::interp::{luma_source, predict_luma, tap_rows};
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

/// The luma prediction of a macroblock at luma (x0, y0), partition by partition, with the
/// explicit weights `wp` applied to the partitions that predict from RefPicList0[0] (8-274),
/// into `out`.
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

/// The luma prediction of a whole macroblock at (x0, y0) from RefPicList0[0] where it lies in
/// the reference, with its stride: `None` where it has to be computed, that is where it is
/// weighted or the average of two planes.
fn luma_in_place<'a>(
    refs: &[&'a RefPicture],
    wp: &PredWeights,
    (x, y): (isize, isize),
    mv: Mv,
) -> Option<(&'a [u8], usize)> {
    let area = Area { x, y, w: 16, h: 16 };
    let (xi, yi, taps) = luma_source(refs[0], area, mv);
    match (wp.luma, taps) {
        (None, (tap, None)) => Some((tap_rows(refs[0], xi, yi, tap), refs[0].luma.stride())),
        _ => None,
    }
}

/// Which samples of the skip probe's prediction the macroblock's constructed samples hold.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Nothing,
    Luma,
    All,
}

/// The same of the chroma.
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
pub(super) fn head(luma_mode: LumaMode, qp: u8, map: LevelMap, inter_8x8: bool, out: &mut MbState) {
    out.head = MbHead {
        luma_mode,
        chroma_mode: 0,
        qp,
        map,
        inter_8x8,
    };
}

/// `inter_transforms` of the one macroblock of mode `mode` that `out.recon` predicts.
pub(super) fn inter_transform(
    mode: &LumaMode,
    src: &SourceMb,
    qp: u8,
    ap: &AnalysisParams,
    out: &MbState,
) -> TransformSize {
    let mut size = [TransformSize::T4x4];
    let may = TransformSize::may_be_8x8(mode, ap);
    inter_transforms(&[&src.y], &[&out.recon.y], &[qp], &[may], ap, &mut size);
    size[0]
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
    // The skip probe reads its luma where it lies in the reference if it can, and predicts
    // into `out.recon` only what a skip needs: the final prediction keeps it when the
    // decision lands on it.
    let (sp, k) = (skip_pred(skip), &ap.kernels);
    let mut held = Held::Nothing;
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
            if inter_code::codes_nothing(src, &out.recon, qp, qpc, ap, &mut out.levels) {
                return head(LumaMode::PSkip { mv: skip }, qp, LevelMap::default(), false, out);
            }
        }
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
