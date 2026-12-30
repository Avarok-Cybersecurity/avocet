//! A macroblock of a B picture by rate and distortion.

use super::choice::Choice;
use super::luma_cost::LumaCost;
use super::{Rd, vectors};
use crate::analysis::bmb::{BParams, INTRA_IN_B_BITS, b_inter};
use crate::analysis::cost::lambda;
use crate::analysis::ctx::MbCtx;
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::LumaMode;
use crate::analysis::neighbours::Neighbours;
use crate::analysis::state::{MbPixels, MbState, SourceMb};
use crate::analysis::{bpred, luma16};
use crate::inter::{BiMotion, Mv};

/// A motion, `None` for direct, and its estimated cost.
type Candidate = (Option<BiMotion>, u32);

/// The cheapest of B_Skip where `skip` says it may be, the estimated candidates `cands`
/// (direct first, without a motion of its own) with either transform, and, if `intra`, Intra;
/// those whose estimate is far above the best one, `least`, are left out.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    rd: &Rd,
    ctx: &MbCtx,
    edges: impl FnOnce() -> Neighbours,
    src: &SourceMb,
    bp: &BParams,
    ap: &AnalysisParams,
    (direct, skip): ([BiMotion; 4], LumaMode),
    (cands, mvd, least): (&[Candidate], [Mv; 2], u32),
    intra: bool,
    out: &mut MbState,
) {
    let k = &ap.kernels;
    let lists = [bp.l0.refs, bp.l1.refs];
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let mut pred = MbPixels::ZERO;
    let mut choice = Choice::new(rd, src, ap, ctx.qp, out);
    for &(motion, cost) in cands {
        if motion.is_some() && !rd.near(cost, least) {
            continue;
        }
        let all = motion.map_or(direct, |m| [m; 4]);
        bpred::luma(lists, x0, y0, &all, &mut pred.y, k);
        bpred::chroma(lists, x0, y0, &all, &mut pred, k);
        match motion {
            Some(m) => choice.inter(b_inter(m, mvd), &pred),
            None => {
                if matches!(skip, LumaMode::BDirect { skip: true, .. }) {
                    choice.skip(skip, &pred);
                }
                if rd.near(cost, least) {
                    choice.inter(
                        LumaMode::BDirect {
                            skip: false,
                            motion: direct,
                        },
                        &pred,
                    );
                }
            }
        }
    }
    if let (true, LumaMode::BInter(from)) = (rd.search.vectors, choice.head().luma_mode) {
        let head = *choice.head();
        let to = vectors::b(&mut LumaCost::new(rd, src, ap, &head), (src, ap), bp, (x0, y0), from);
        if to != from {
            let all = [to.motion; 4];
            bpred::luma(lists, x0, y0, &all, &mut pred.y, k);
            bpred::chroma(lists, x0, y0, &all, &mut pred, k);
            choice.inter_alike(LumaMode::BInter(to), &pred);
        }
    }
    if intra {
        let nb = edges();
        let i16 = luma16::choose(&nb, &src.y, ap.metric, k);
        if rd.near(i16.1 + lambda(ctx.qp) * INTRA_IN_B_BITS, least) {
            choice.intra(&nb, i16);
        }
    }
}
