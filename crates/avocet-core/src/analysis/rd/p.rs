//! A macroblock of a P picture by rate and distortion.

use super::Rd;
use super::choice::Choice;
use crate::analysis::cost::lambda;
use crate::analysis::ctx::MbCtx;
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{InterPred, LumaMode};
use crate::analysis::luma16;
use crate::analysis::motion::{Candidate, InterParams};
use crate::analysis::neighbours::Neighbours;
use crate::analysis::p_pred::{predict_mb_chroma, predict_mb_luma};
use crate::analysis::pmb::INTRA_IN_P_BITS;
use crate::analysis::state::{MbPixels, MbState, SourceMb};

/// The cheapest of P_Skip (`skip`), the searched partitionings `tried` with either transform,
/// and Intra; those whose estimate is far above the best one, `least`, are left out.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    rd: &Rd,
    ctx: &MbCtx,
    edges: impl FnOnce() -> Neighbours,
    src: &SourceMb,
    ip: &InterParams,
    ap: &AnalysisParams,
    skip: InterPred,
    (tried, least): (&[Option<Candidate>; 4], u32),
    out: &mut MbState,
) {
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let predict = |p: &InterPred| {
        let mut pred = MbPixels::ZERO;
        predict_mb_luma(ip.refs, &ip.weights, x0, y0, p, &ap.kernels, &mut pred);
        predict_mb_chroma(ip.refs, &ip.weights, x0, y0, p, &ap.kernels, &mut pred);
        pred
    };
    let mut choice = Choice::new(rd, src, ap, ctx.qp, out);
    choice.skip(LumaMode::PSkip { mv: skip.mv[0] }, &predict(&skip));
    for c in tried.iter().flatten().filter(|c| rd.near(c.cost, least)) {
        choice.inter(LumaMode::Inter(c.pred), &predict(&c.pred));
    }
    let nb = edges();
    let i16 = luma16::choose(&nb, &src.y, ap.metric, &ap.kernels);
    if rd.near(i16.1 + lambda(ctx.qp) * INTRA_IN_P_BITS, least) {
        choice.intra(&nb, i16);
    }
}
