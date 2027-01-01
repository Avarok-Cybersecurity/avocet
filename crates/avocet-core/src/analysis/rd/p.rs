//! A macroblock of a P picture by rate and distortion.

use super::choice::Choice;
use super::luma_cost::LumaCost;
use super::{Rd, vectors};
use crate::analysis::cost::lambda;
use crate::analysis::ctx::MbCtx;
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{InterPred, LumaMode};
use crate::analysis::luma16;
use crate::analysis::motion::{Candidate, MbSearch};
use crate::analysis::neighbours::Neighbours;
use crate::analysis::p_pred::{predict_mb_chroma, predict_mb_luma};
use crate::analysis::pmb::INTRA_IN_P_BITS;
use crate::analysis::state::{MbPixels, MbState, SourceMb};

/// The prediction `out.recon` holds as `decide` starts, which it then need not make again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    /// P_Skip's.
    Skip,
    /// That of the first partitioning tried.
    First,
}

/// The cheapest of P_Skip (`skip`), the searched partitionings `tried` with either transform,
/// and Intra; those whose estimate is far above the best one, `least`, are left out.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    rd: &Rd,
    ctx: &MbCtx,
    edges: impl FnOnce() -> Neighbours,
    src: &SourceMb,
    ap: &AnalysisParams,
    skip: InterPred,
    (tried, least): (&[Option<Candidate>; 4], u32),
    search: &MbSearch,
    held: Held,
    out: &mut MbState,
) {
    let (ip, x0, y0) = (search.ip, search.x0, search.y0);
    let predict = |p: &InterPred| {
        let mut pred = MbPixels::ZERO;
        predict_mb_luma(ip.refs, &ip.weights, x0, y0, p, &ap.kernels, &mut pred);
        predict_mb_chroma(ip.refs, &ip.weights, x0, y0, p, &ap.kernels, &mut pred);
        pred
    };
    let had = out.recon.clone();
    let mut choice = Choice::new(rd, src, ap, ctx.qp, out);
    let of = |p: &InterPred, is: Held| if held == is { had.clone() } else { predict(p) };
    choice.skip(LumaMode::PSkip { mv: skip.mv[0] }, &of(&skip, Held::Skip));
    for (i, c) in tried.iter().enumerate() {
        if let Some(c) = c.as_ref().filter(|c| rd.near(c.cost, least)) {
            let pred = if i == 0 {
                of(&c.pred, Held::First)
            } else {
                predict(&c.pred)
            };
            choice.inter(LumaMode::Inter(c.pred), &pred);
        }
    }
    if let (true, LumaMode::Inter(from)) = (rd.search.vectors, choice.head().luma_mode) {
        let head = *choice.head();
        let to = vectors::p(&mut LumaCost::new(rd, src, ap, &head), search, from);
        if to != from {
            choice.inter_alike(LumaMode::Inter(to), &predict(&to));
        }
    }
    let nb = edges();
    let i16 = luma16::choose(&nb, &src.y, ap.metric, &ap.kernels);
    if rd.near(i16.1 + lambda(ctx.qp) * INTRA_IN_P_BITS, least) {
        choice.intra(&nb, i16);
    }
}
