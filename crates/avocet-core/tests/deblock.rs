//! Deblocking (8.7): boundary strength for intra pictures (8.7.2.1), threshold tables
//! (Tables 8-16, 8-17) against hand-copied entries, and the sample filters (8.7.2.3,
//! 8.7.2.4) against the equations evaluated directly.

mod common;

use avocet_core::analysis::{InterPred, LumaMode, MbRecord};
use avocet_core::deblock::filter::{Thresholds, filter_lanes};
use avocet_core::deblock::tables::{ALPHA_BETA, TC0};
use avocet_core::deblock::{MbSide, mb_bs, strength as shipped};
use avocet_core::inter::{Mv, Partition};
use common::state::{Lists, head, state};
use common::strength::{self, EdgeMb, Side};
use proptest::prelude::*;

#[test]
fn bs_rules() {
    // Frame macroblocks, both sides intra: bS 4 on a macroblock edge, 3 inside (8.7.2.1).
    assert_eq!(strength::intra(true), 4);
    assert_eq!(strength::intra(false), 3);
}

fn mb(luma_mode: LumaMode) -> MbRecord {
    MbRecord::of(&head(luma_mode), true)
}

fn whole(ref_idx: u8, mv: Mv) -> LumaMode {
    LumaMode::Inter(InterPred {
        part: Partition::P16x16,
        ref_idx: [ref_idx; 4],
        mv: [mv; 4],
        mvd: [Mv::ZERO; 4],
    })
}

fn inter(ref_idx: u8, mv: Mv) -> MbRecord {
    mb(whole(ref_idx, mv))
}

/// bS of block (3, 1) of `p` against (0, 1) of `q`; the encoder's too on a macroblock edge.
fn bs(p: &MbRecord, q: &MbRecord, refs: &[u32], mb_edge: bool) -> u8 {
    let shipped = [p, q].map(shipped::EdgeMb::of);
    let [left, cur] = shipped.each_ref().map(|mb| MbSide { mb, refs, refs1: &[] });
    let (p, q) = (EdgeMb::of(p), EdgeMb::of(q));
    let want = strength::bs(
        &Side {
            mb: &p,
            blk: (3, 1),
            refs,
            refs1: &[],
        },
        &Side {
            mb: &q,
            blk: (0, 1),
            refs,
            refs1: &[],
        },
        mb_edge,
    );
    if mb_edge {
        assert_eq!(mb_bs(&cur, Some(&left), None)[0][0][1], want, "the encoder's bS");
    }
    want
}

#[test]
fn bs_inter_rules() {
    let refs = [7, 9, 7];
    let a = inter(0, Mv::new(4, -2));
    let intra = mb(LumaMode::I16x16 { mode: 2 });
    assert_eq!(bs(&a, &intra, &refs, true), 4, "intra on a macroblock edge");
    assert_eq!(bs(&intra, &a, &refs, false), 3, "intra inside");
    let mut lists = Lists::default();
    let with = |l: &Lists| MbRecord::of(&state(whole(0, Mv::new(4, -2)), 0, 26, l).head, true);
    lists.luma[5][3] = -1; // luma4x4BlkIdx 5 is block (3, 0): not on the edge
    let coded = with(&lists);
    assert_eq!(
        bs(&a, &coded, &refs, true),
        0,
        "coefficients away from the edge do not count"
    );
    lists.luma[2][0] = 1; // block (0, 1): q0's block
    let coded = with(&lists);
    assert_eq!(bs(&a, &coded, &refs, true), 2, "q0's block has coefficients");
    assert_eq!(
        bs(&a, &inter(1, Mv::new(4, -2)), &refs, true),
        1,
        "different reference picture"
    );
    assert_eq!(
        bs(&a, &inter(2, Mv::new(4, -2)), &refs, true),
        0,
        "same picture through another index"
    );
    assert_eq!(
        bs(&a, &inter(0, Mv::new(8, -2)), &refs, true),
        1,
        "horizontal difference of 4"
    );
    assert_eq!(bs(&a, &inter(0, Mv::new(1, 1)), &refs, true), 0, "differences of 3");
    assert_eq!(
        bs(&a, &inter(0, Mv::new(4, 2)), &refs, false),
        1,
        "vertical difference of 4"
    );
    let skip = mb(LumaMode::PSkip { mv: Mv::new(4, -2) });
    assert_eq!(bs(&skip, &a, &refs, true), 0, "P_Skip is reference 0 with its vector");
}

#[test]
fn tables_match_standard() {
    let alpha = [
        (0, 0),
        (15, 0),
        (16, 4),
        (17, 4),
        (18, 5),
        (25, 13),
        (26, 15),
        (30, 25),
        (39, 71),
        (45, 144),
        (50, 255),
        (51, 255),
    ];
    let beta = [
        (0, 0),
        (15, 0),
        (16, 2),
        (19, 3),
        (22, 3),
        (23, 4),
        (26, 6),
        (33, 9),
        (40, 13),
        (47, 16),
        (50, 18),
        (51, 18),
    ];
    for (i, a) in alpha {
        assert_eq!(ALPHA_BETA[i].0, a, "alpha' at indexA {i}");
    }
    for (i, b) in beta {
        assert_eq!(ALPHA_BETA[i].1, b, "beta' at indexB {i}");
    }
    let tc0 = [
        (22, 1, 0),
        (23, 1, 1),
        (21, 2, 1),
        (17, 3, 1),
        (33, 1, 2),
        (37, 1, 3),
        (51, 1, 13),
        (31, 2, 2),
        (51, 2, 17),
        (27, 3, 2),
        (44, 3, 11),
        (51, 3, 25),
    ];
    for (i, bs, t) in tc0 {
        assert_eq!(TC0[i][bs - 1], t, "tC0' at indexA {i} bS {bs}");
    }
}

/// 8.7.2: filterSamplesFlag, then 8.7.2.3 / 8.7.2.4 for 8-bit samples.
fn by_equations(s: [i32; 8], bs: u8, chroma: bool, idx_a: usize, alpha: i32, beta: i32) -> [i32; 8] {
    let [p3, p2, p1, p0, q0, q1, q2, q3] = s;
    let flag = bs != 0 && (p0 - q0).abs() < alpha && (p1 - p0).abs() < beta && (q1 - q0).abs() < beta;
    if !flag {
        return s;
    }
    let (ap, aq) = ((p2 - p0).abs(), (q2 - q0).abs());
    let clip1 = |v: i32| v.clamp(0, 255);
    let mut out = s;
    if bs < 4 {
        let tc0 = i32::from(TC0[idx_a][usize::from(bs) - 1]);
        let tc = if chroma {
            tc0 + 1
        } else {
            tc0 + i32::from(ap < beta) + i32::from(aq < beta)
        };
        let delta = ((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3).clamp(-tc, tc);
        out[3] = clip1(p0 + delta);
        out[4] = clip1(q0 - delta);
        if !chroma && ap < beta {
            out[2] = p1 + ((p2 + ((p0 + q0 + 1) >> 1) - (p1 << 1)) >> 1).clamp(-tc0, tc0);
        }
        if !chroma && aq < beta {
            out[5] = q1 + ((q2 + ((p0 + q0 + 1) >> 1) - (q1 << 1)) >> 1).clamp(-tc0, tc0);
        }
        return out;
    }
    if !chroma && ap < beta && (p0 - q0).abs() < (alpha >> 2) + 2 {
        out[3] = (p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3;
        out[2] = (p2 + p1 + p0 + q0 + 2) >> 2;
        out[1] = (2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3;
    } else {
        out[3] = (2 * p1 + p0 + q1 + 2) >> 2;
    }
    if !chroma && aq < beta && (p0 - q0).abs() < (alpha >> 2) + 2 {
        out[4] = (p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3;
        out[5] = (p0 + q0 + q1 + q2 + 2) >> 2;
        out[6] = (2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3;
    } else {
        out[4] = (2 * q1 + q0 + p1 + 2) >> 2;
    }
    out
}

/// Samples near an edge: a step plus small noise, so that every branch is reached.
fn samples() -> impl Strategy<Value = [i32; 8]> {
    (0i32..=255, -40i32..=40, prop::array::uniform8(-6i32..=6)).prop_map(|(base, step, noise)| {
        core::array::from_fn(|k| (base + if k >= 4 { step } else { 0 } + noise[k]).clamp(0, 255))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn filter_vs_equations(s in samples(), bs in 0u8..=4, chroma: bool, qp_p in 0u8..=51, qp_q in 0u8..=51, a in -6i32..=6, b in -6i32..=6) {
        let t = Thresholds::new(qp_p, qp_q, 2 * a, 2 * b);
        // 8-453..8-459
        let qpav = (i32::from(qp_p) + i32::from(qp_q) + 1) >> 1;
        let idx_a = (qpav + 2 * a).clamp(0, 51) as usize;
        let idx_b = (qpav + 2 * b).clamp(0, 51) as usize;
        prop_assert_eq!(t.index_a, idx_a);
        let (alpha, beta) = (i32::from(ALPHA_BETA[idx_a].0), i32::from(ALPHA_BETA[idx_b].1));
        prop_assert_eq!((t.alpha, t.beta), (alpha, beta));
        let mut lanes: [[u8; 1]; 8] = core::array::from_fn(|n| [s[n] as u8]);
        filter_lanes(&mut lanes, &[bs], chroma, &t);
        let got: [i32; 8] = core::array::from_fn(|n| i32::from(lanes[n][0]));
        prop_assert_eq!(got, by_equations(s, bs, chroma, idx_a, alpha, beta));
        prop_assert_eq!((got[0], got[7]), (s[0], s[7]), "p3 and q3 are never modified");
    }

    /// The lane-wise filter (WP9): sixteen sample sets across one edge at once, each with
    /// its own bS, equal lane by lane to the equations.
    #[test]
    fn filter_lanes_vs_equations(sets in prop::array::uniform16(samples()), bs in prop::array::uniform16(0u8..=4), chroma: bool, qp_p in 0u8..=51, qp_q in 0u8..=51, a in -6i32..=6, b in -6i32..=6) {
        let t = Thresholds::new(qp_p, qp_q, 2 * a, 2 * b);
        let (alpha, beta) = (t.alpha, t.beta);
        let mut rows: [[u8; 16]; 8] = core::array::from_fn(|n| core::array::from_fn(|k| sets[k][n] as u8));
        filter_lanes(&mut rows, &bs, chroma, &t);
        for k in 0..16 {
            let got: [i32; 8] = core::array::from_fn(|n| i32::from(rows[n][k]));
            prop_assert_eq!(got, by_equations(sets[k], bs[k], chroma, t.index_a, alpha, beta), "lane {}", k);
        }
    }
}
