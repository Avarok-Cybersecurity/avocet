//! The prediction samples of a macroblock of a P picture, partition by partition.

use super::decision::InterPred;
use super::state::MbPixels;
use crate::frame::RefPicture;
use crate::inter::chroma_mc::predict_chroma;
use crate::inter::interp::{luma_source, predict_luma, tap_rows};
use crate::inter::weight::{PredWeights, weigh};
use crate::inter::{Area, Mv, Partition};
use crate::kernels::Kernels;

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
pub(super) fn predict_mb_luma(
    refs: &[&RefPicture],
    wp: &PredWeights,
    x0: isize,
    y0: isize,
    p: &InterPred,
    k: &Kernels,
    out: &mut MbPixels,
) {
    for idx in 0..p.part.count() {
        predict_part_luma(refs, wp, (x0, y0), p, idx, k, &mut out.y);
    }
}

/// `predict_mb_luma` of partition `idx` alone.
pub(super) fn predict_part_luma(
    refs: &[&RefPicture],
    wp: &PredWeights,
    (x0, y0): (isize, isize),
    p: &InterPred,
    idx: usize,
    k: &Kernels,
    out: &mut [u8; 256],
) {
    let (luma, px, py) = part_area(p, idx, x0, y0);
    let pic = refs[usize::from(p.ref_idx[idx])];
    let out = &mut out[py * 16 + px..];
    predict_luma(pic, luma, p.mv[idx], out, 16, k);
    if let (0, Some(l)) = (p.ref_idx[idx], wp.luma) {
        weigh(out, 16, luma.w, luma.h, wp.luma_log2_denom, l);
    }
}

/// The luma prediction of a whole macroblock at (x0, y0) from RefPicList0[0] where it lies in
/// the reference, with its stride: `None` where it has to be computed, that is where it is
/// weighted or the average of two planes.
pub(super) fn luma_in_place<'a>(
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

/// `predict_mb_luma` of the chroma.
pub(super) fn predict_mb_chroma(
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
pub(super) fn same_prediction(a: &InterPred, b: &InterPred) -> bool {
    let n = a.part.count();
    a.part == b.part && a.ref_idx[..n] == b.ref_idx[..n] && a.mv[..n] == b.mv[..n]
}

pub(super) fn skip_pred(mv: Mv) -> InterPred {
    InterPred {
        part: Partition::P16x16,
        ref_idx: [0; 4],
        mv: [mv; 4],
        mvd: [Mv::ZERO; 4],
    }
}
