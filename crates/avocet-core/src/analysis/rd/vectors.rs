//! The vectors of the cheapest inter macroblock moved a quarter sample where that lowers its
//! cost by rate and distortion, as `LumaCost` estimates it.

use super::luma_cost::LumaCost;
use crate::analysis::bmb::BParams;
use crate::analysis::bpred;
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{BPred, InterPred, LumaMode};
use crate::analysis::motion::{MbSearch, place};
use crate::analysis::p_pred::predict_part_luma;
use crate::analysis::state::SourceMb;
use crate::inter::mvpred::predict;
use crate::inter::search::{Block, Window};
use crate::inter::{Area, BlockMotion, Mv};

const CROSS: [Mv; 4] = [Mv::new(0, -1), Mv::new(-1, 0), Mv::new(1, 0), Mv::new(0, 1)];

/// Whether a vector of the distortion `cost` is worth more than an estimate where the one it
/// departs from has `from`: up to 4 % above it.
fn near(cost: u32, from: u32) -> bool {
    u64::from(cost) * 100 <= u64::from(from) * 104
}

/// The cheapest so far, and its cost once it was needed.
struct Best<T> {
    at: T,
    cost: Option<i64>,
}

impl<T: Copy> Best<T> {
    /// Takes `to` if it costs less; `cost` may stop counting at the limit it is given.
    fn try_out(&mut self, to: T, mut cost: impl FnMut(&T, i64) -> i64) {
        let least = match self.cost {
            Some(least) => least,
            None => cost(&self.at, i64::MAX),
        };
        let c = cost(&to, least);
        (self.at, self.cost) = if c < least {
            (to, Some(c))
        } else {
            (self.at, Some(least))
        };
    }
}

fn moved(mv: Mv, d: Mv) -> Mv {
    Mv::new(mv.x + d.x, mv.y + d.y)
}

/// The vector differences of `p`, each partition predicted from those before it.
fn set_differences(s: &MbSearch, p: &mut InterPred) {
    let mut cur = [BlockMotion::INTRA; 16];
    for idx in 0..p.part.count() {
        let (mv, ref_idx) = (p.mv[idx], p.ref_idx[idx] as i8);
        p.mvd[idx] = mv - predict(s.nb, &cur, p.part, idx, ref_idx);
        place(&mut cur, &p.part.rect(idx), BlockMotion { ref_idx, mv });
    }
}

/// `at` with each partition's vector, in turn, moved to the cheapest of its four neighbours,
/// its prediction and itself.
pub(super) fn p(luma: &mut LumaCost, s: &MbSearch, at: InterPred) -> InterPred {
    let mut pred = [0; 256];
    let mut best = Best { at, cost: None };
    for idx in 0..at.part.count() {
        best.cost = None;
        let r = at.part.rect(idx);
        let covered = |q: &usize| at.part.part_of(2 * (q % 2), 2 * (q / 2)) == idx;
        let mut cost = |p: &InterPred, limit: i64| {
            let mut c = luma.motion(&LumaMode::Inter(*p));
            if c < limit {
                predict_part_luma(s.ip.refs, &s.ip.weights, (s.x0, s.y0), p, idx, s.k, &mut pred);
            }
            for q in (0..4).filter(covered) {
                if c >= limit {
                    break;
                }
                c += luma.quadrant(q, &pred);
            }
            c
        };
        let (from, centre) = (best.at, best.at.mv[idx]);
        let mvp = centre - from.mvd[idx];
        let around = s.of(&r, usize::from(from.ref_idx[idx]), mvp);
        let base = around.subpel_cost(centre, s.metric);
        for d in CROSS.into_iter().chain((mvp != centre).then(|| mvp - centre)) {
            let mut p = best.at;
            p.mv[idx] = moved(centre, d);
            if around.window.contains(p.mv[idx]) && near(around.subpel_cost(p.mv[idx], s.metric), base) {
                set_differences(s, &mut p);
                best.try_out(p, &mut cost);
            }
        }
    }
    best.at
}

/// `at` with the vector of each list it uses, in turn, moved to the cheapest of its four
/// neighbours and itself; the macroblock is at luma `(x0, y0)`.
pub(super) fn b(
    luma: &mut LumaCost,
    (src, ap): (&SourceMb, &AnalysisParams),
    bp: &BParams,
    (x0, y0): (isize, isize),
    at: BPred,
) -> BPred {
    let k = &ap.kernels;
    let lists = [bp.l0.refs, bp.l1.refs];
    let predict = |p: &BPred, out: &mut [u8; 256]| bpred::luma(lists, x0, y0, &[p.motion; 4], out, k);
    let mut pred = [0; 256];
    let mut estimate = |p: &BPred| {
        predict(p, &mut pred);
        k.distortion_n(ap.metric, &src.y, &pred, 16)
    };
    let mut pred = [0; 256];
    let mut cost = |p: &BPred, limit: i64| {
        let mut c = luma.motion(&LumaMode::BInter(*p));
        if c < limit {
            predict(p, &mut pred);
        }
        for q in 0..4 {
            if c >= limit {
                break;
            }
            c += luma.quadrant(q, &pred);
        }
        c
    };
    let area = Area {
        x: x0,
        y: y0,
        w: 16,
        h: 16,
    };
    let whole = Block {
        src: &src.y,
        stride: 16,
        area,
    };
    let mut best = Best { at, cost: None };
    for (list, ip) in [&bp.l0, &bp.l1].into_iter().enumerate() {
        let from = best.at;
        let of_list = from.motion.list(list);
        let Ok(ref_idx) = usize::try_from(of_list.ref_idx) else {
            continue;
        };
        let window = Window::bounds(ip.refs[ref_idx], &whole, &ip.limits);
        let base = estimate(&from);
        for d in CROSS {
            let mv = moved(of_list.mv, d);
            let mut motion = best.at.motion;
            *[&mut motion.l0, &mut motion.l1][list] = BlockMotion { mv, ..of_list };
            let mut mvd = best.at.mvd;
            mvd[list] = moved(from.mvd[list], d);
            let p = BPred { motion, mvd };
            if window.contains(mv) && near(estimate(&p), base) {
                best.try_out(p, &mut cost);
            }
        }
    }
    best.at
}
