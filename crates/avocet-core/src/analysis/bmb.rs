//! Mode decision for one macroblock of a non-reference B picture: B_Skip when the spatial
//! direct prediction leaves nothing to code, otherwise the cheapest of B_Direct_16x16,
//! B_L0_16x16, B_L1_16x16, B_Bi_16x16 (the average of the two searched predictions, 8-273)
//! and Intra, then the residual.

use super::bpred;
use super::cost::{I16X16_MB_BITS, lambda};
use super::ctx::MbCtx;
use super::decide::{AnalysisParams, analyse_mb_with, inter_transform};
use super::decision::{BPred, InterPred, LumaMode};
use super::inter_code;
use super::luma16;
use super::motion::{InterParams, MbSearch};
use super::neighbours::Neighbours;
use super::pmb::head;
use super::rd::{self, Rd};
use super::state::{LevelMap, MbState, SourceMb};
use crate::inter::direct::spatial;
use crate::inter::mvpred::MotionNb;
use crate::inter::search::mvd_bits;
use crate::inter::{BiMotion, BlockMotion, Mv};
use crate::transform::quant::{DeadZone, dc_threshold};
use crate::transform::scale::chroma_qp;

/// Bits of mb_type ue(v) in a B slice: B_Direct_16x16 (0), B_L0/B_L1_16x16 (1, 2),
/// B_Bi_16x16 (3); an intra type adds 23 to its I-slice value (about 4 more bits).
const DIRECT_BITS: u32 = 1;
const ONE_LIST_BITS: u32 = 3;
const BI_BITS: u32 = 5;
pub(super) const INTRA_IN_B_BITS: u32 = I16X16_MB_BITS + 4;

/// The two lists of a B picture (one active reference each, as the slices code them) and
/// the co-located corner motion of RefPicList1[0], by macroblock address.
#[derive(Clone, Copy, Debug)]
pub struct BParams<'a> {
    pub l0: InterParams<'a>,
    pub l1: InterParams<'a>,
    pub col: &'a [[BlockMotion; 4]],
}

/// Whether a direct macroblock may be coded as B_Skip: OpenH264 (2.x, as the `openh264`
/// crate 0.9 builds it) does not filter the internal edges of B_Skip macroblocks, which
/// 8.7.2.1 filters wherever the quadrants' motion differs. Such a macroblock is coded as
/// B_Direct_16x16 instead (a few bits more), whose internal edges both decoders filter.
fn uniform(motion: &[BiMotion; 4]) -> bool {
    motion.iter().all(|m| *m == motion[0])
}

/// `edges` gathers the macroblock's intra neighbours, read only where intra is tried.
#[allow(clippy::too_many_arguments)]
pub fn analyse_b_mb(
    ctx: &MbCtx,
    edges: impl FnOnce() -> Neighbours,
    mnb: [&MotionNb; 2],
    src: &SourceMb,
    bp: &BParams,
    ap: &AnalysisParams,
    rd: Option<&Rd>,
    out: &mut MbState,
) {
    let (qp, lam) = (ctx.qp, lambda(ctx.qp));
    let qpc = chroma_qp(qp, ap.chroma_qp_offset);
    let (x0, y0) = ((16 * ctx.mb_x) as isize, (16 * ctx.mb_y) as isize);
    let lists = [bp.l0.refs, bp.l1.refs];
    let direct = spatial(mnb, &bp.col[ctx.addr]);
    // The direct prediction stands in `out.recon` until another mode wins.
    bpred::luma(lists, x0, y0, &direct, &mut out.recon.y, &ap.kernels);
    let skip_bound = 16 * dc_threshold(qp, DeadZone::Inter);
    let skip = LumaMode::BDirect {
        skip: uniform(&direct),
        motion: direct,
    };
    let mut still = false;
    if bp.l0.motion.early_skip && ap.kernels.sad16(&src.y, 16, &out.recon.y, 16, 16) < skip_bound {
        bpred::chroma(lists, x0, y0, &direct, &mut out.recon, &ap.kernels);
        still = inter_code::codes_nothing(src, &out.recon, qp, qpc, ap, &mut out.levels);
        if still && rd.is_none_or(|rd| rd.settled(src, &out.recon, qp)) {
            return head(skip, qp, LevelMap::default(), false, out);
        }
    }
    let skipped = ap.kernels.distortion_n(ap.metric, &src.y, &out.recon.y, 16);
    let most = match rd {
        Some(rd) if still => rd.refined_beside(skipped),
        _ => u32::MAX,
    };
    let search = |list: usize, ip: &InterParams| {
        let s = MbSearch {
            src: &src.y,
            addr: ctx.addr,
            x0,
            y0,
            nb: mnb[list],
            ip,
            lambda: lam,
            metric: ap.metric,
            k: &ap.kernels,
        };
        s.best_16x16_in(ip.refs.len(), direct[0].list(list).mv, most)
    };
    let (c0, c1) = (search(0, &bp.l0), search(1, &bp.l1));
    let one = |p: &InterPred| BlockMotion {
        ref_idx: p.ref_idx[0] as i8,
        mv: p.mv[0],
    };
    let rate = |p: &InterPred| mvd_bits(p.mvd[0], Mv::ZERO);
    let (m0, m1) = (one(&c0.pred), one(&c1.pred));
    let (only0, only1, both) = (
        BiMotion {
            l0: m0,
            l1: BlockMotion::INTRA,
        },
        BiMotion {
            l0: BlockMotion::INTRA,
            l1: m1,
        },
        BiMotion { l0: m0, l1: m1 },
    );
    // The searches' costs are the distortion plus the vector's bits already; Bi averages their predictions.
    let mut bi_luma = [0u8; 256];
    bpred::luma(lists, x0, y0, &[both; 4], &mut bi_luma, &ap.kernels);
    let bi_bits = rate(&c0.pred) + rate(&c1.pred) + BI_BITS;
    let cands = [
        (None, skipped + lam * DIRECT_BITS),
        (Some(only0), c0.cost + lam * ONE_LIST_BITS),
        (Some(only1), c1.cost + lam * ONE_LIST_BITS),
        (
            Some(both),
            ap.kernels.distortion_n(ap.metric, &src.y, &bi_luma, 16) + lam * bi_bits,
        ),
    ];
    let best = cands.into_iter().min_by_key(|c| c.1).expect("four candidates");
    if still && best.0.is_none() {
        return head(skip, qp, LevelMap::default(), false, out);
    }
    // Intra is tried only next to intra: left or above intra in both lists' motion, or an
    // intra co-located block in the anchor. Elsewhere it nearly never wins in a B picture
    // and costs 4 % of parkrun's time (18-bframes-record).
    let intra_nb =
        |b: Option<BlockMotion>, c: Option<BlockMotion>| b.zip(c).is_some_and(|(b, c)| b.ref_idx < 0 && c.ref_idx < 0);
    let near_intra = intra_nb(mnb[0].left[0], mnb[1].left[0])
        || intra_nb(mnb[0].top[0], mnb[1].top[0])
        || bp.col[ctx.addr].iter().any(|b| b.ref_idx < 0);
    if let Some(rd) = rd {
        // Beside a skip that codes nothing, only the motion estimated cheapest is coded.
        let pair = [cands[0], best];
        let cands = if still { &pair[..] } else { &cands[..] };
        let mvd = [c0.pred.mvd[0], c1.pred.mvd[0]];
        return rd::b::decide(
            rd,
            ctx,
            edges,
            src,
            bp,
            ap,
            (direct, skip),
            (cands, mvd, best.1),
            near_intra && !still,
            out,
        );
    }
    if near_intra && best.1 > skip_bound {
        let nb = edges();
        let i16 = luma16::choose(&nb, &src.y, ap.metric, &ap.kernels);
        if i16.1 + lam * INTRA_IN_B_BITS < best.1 {
            return analyse_mb_with(&nb, src, &ap.in_inter_picture(), i16, out);
        }
    }
    let motion = best.0.map_or(direct, |m| [m; 4]);
    match best.0 {
        None => {}
        Some(m) if m == both => out.recon.y = bi_luma,
        Some(_) => bpred::luma(lists, x0, y0, &motion, &mut out.recon.y, &ap.kernels),
    }
    bpred::chroma(lists, x0, y0, &motion, &mut out.recon, &ap.kernels);
    let mode = match best.0 {
        None => LumaMode::BDirect {
            skip: false,
            motion: direct,
        },
        Some(motion) => b_inter(motion, [c0.pred.mvd[0], c1.pred.mvd[0]]),
    };
    inter_code::code(src, qp, qpc, ap, inter_transform(&mode, src, qp, ap, out), out);
    let (map, t8) = (out.head.map, out.head.inter_8x8);
    let mode = if best.0.is_none() && map.is_empty() { skip } else { mode };
    head(mode, qp, map, t8, out);
}

/// The macroblock type of `motion`, whose searches left the differences `mvd`.
pub(super) fn b_inter(motion: BiMotion, mvd: [Mv; 2]) -> LumaMode {
    let used = |l: usize| if motion.list(l).ref_idx >= 0 { mvd[l] } else { Mv::ZERO };
    LumaMode::BInter(BPred {
        motion,
        mvd: [used(0), used(1)],
    })
}
