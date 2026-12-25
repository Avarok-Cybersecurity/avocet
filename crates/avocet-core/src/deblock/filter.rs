//! Filtering of the sample sets across one edge (8.7.2, 8.7.2.2-8.7.2.4), 8-bit.

use super::tables::{ALPHA_BETA, TC0};
use avocet_simd::EdgeFilter;

/// The thresholds of one edge: indexA, alpha and beta (8-453..8-459, bit depth 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub index_a: usize,
    pub alpha: i32,
    pub beta: i32,
}

impl Thresholds {
    pub fn new(qp_p: u8, qp_q: u8, offset_a: i32, offset_b: i32) -> Thresholds {
        let qpav = (i32::from(qp_p) + i32::from(qp_q) + 1) >> 1;
        let index_a = (qpav + offset_a).clamp(0, 51) as usize;
        let index_b = (qpav + offset_b).clamp(0, 51) as usize;
        Thresholds {
            index_a,
            alpha: i32::from(ALPHA_BETA[index_a].0),
            beta: i32::from(ALPHA_BETA[index_b].1),
        }
    }
}

impl Thresholds {
    /// The kernel parameters of an edge with these thresholds and per-segment bS, or `None`
    /// when no sample of it can change: every bS 0, or alpha or beta 0 (filterSamplesFlag
    /// needs |p0 - q0| < alpha and |p1 - p0| < beta, 8-460).
    pub fn edge(&self, bs: [u8; 4]) -> Option<EdgeFilter> {
        if bs == [0; 4] || self.alpha == 0 || self.beta == 0 {
            return None;
        }
        let tc0 = core::array::from_fn(|k| match bs[k] {
            b @ 1..=3 => TC0[self.index_a][usize::from(b) - 1],
            _ => 0,
        });
        Some(EdgeFilter {
            alpha: self.alpha as u8,
            beta: self.beta as u8,
            bs,
            tc0,
        })
    }
}

/// Filters `N` sample sets across one edge (8.7.2.3, 8.7.2.4), written without branches so
/// that it runs lane-wise:
/// `s[n][k]` is sample n (p3 first) of set k, and set k uses `bs[k]`.
pub fn filter_lanes<const N: usize>(s: &mut [[u8; N]; 8], bs: &[u8; N], chroma: bool, t: &Thresholds) {
    let tc0s = &TC0[t.index_a];
    let tc0: [u8; N] = core::array::from_fn(|k| match bs[k] {
        1..=3 => tc0s[usize::from(bs[k]) - 1],
        _ => 0,
    });
    filter_lanes_tc(s, bs, &tc0, chroma, t.alpha as u8, t.beta as u8);
}

/// `filter_lanes` given each set's tC0 (Table 8-17 for its bS; ignored unless bS is 1..=3)
/// and alpha and beta instead of the indices: the form the edge kernels share.
pub fn filter_lanes_tc<const N: usize>(
    s: &mut [[u8; N]; 8],
    bs: &[u8; N],
    tc0: &[u8; N],
    chroma: bool,
    alpha: u8,
    beta: u8,
) {
    let (alpha, beta) = (i16::from(alpha), i16::from(beta));
    let tc0: [i16; N] = core::array::from_fn(|k| match bs[k] {
        1..=3 => i16::from(tc0[k]),
        _ => 0,
    });
    let luma = i16::from(!chroma);
    let [r3, r2, r1, r0, q0r, q1r, q2r, q3r] = s;
    for k in 0..N {
        let (p3, p2, p1, p0) = (i16::from(r3[k]), i16::from(r2[k]), i16::from(r1[k]), i16::from(r0[k]));
        let (q0, q1, q2, q3) = (
            i16::from(q0r[k]),
            i16::from(q1r[k]),
            i16::from(q2r[k]),
            i16::from(q3r[k]),
        );
        let on = (bs[k] != 0) & ((p0 - q0).abs() < alpha) & ((p1 - p0).abs() < beta) & ((q1 - q0).abs() < beta);
        let strong_edge = bs[k] == 4;
        let (ap, aq) = (i16::from((p2 - p0).abs() < beta), i16::from((q2 - q0).abs() < beta));
        // bS < 4 (8.7.2.3).
        let tc = tc0[k] + if chroma { 1 } else { ap + aq };
        let delta = ((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3).max(-tc).min(tc);
        let avg = (p0 + q0 + 1) >> 1;
        let n_p1 = p1 + luma * ap * ((p2 + avg - (p1 << 1)) >> 1).max(-tc0[k]).min(tc0[k]);
        let n_q1 = q1 + luma * aq * ((q2 + avg - (q1 << 1)) >> 1).max(-tc0[k]).min(tc0[k]);
        let (n_p0, n_q0) = ((p0 + delta).clamp(0, 255), (q0 - delta).clamp(0, 255));
        // bS == 4 (8.7.2.4).
        let small = (p0 - q0).abs() < ((alpha >> 2) + 2);
        let (sp, sq) = ((luma * ap != 0) & small, (luma * aq != 0) & small);
        let s_p0 = if sp {
            (p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3
        } else {
            (2 * p1 + p0 + q1 + 2) >> 2
        };
        let s_p1 = if sp { (p2 + p1 + p0 + q0 + 2) >> 2 } else { p1 };
        let s_p2 = if sp {
            (2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3
        } else {
            p2
        };
        let s_q0 = if sq {
            (p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3
        } else {
            (2 * q1 + q0 + p1 + 2) >> 2
        };
        let s_q1 = if sq { (p0 + q0 + q1 + q2 + 2) >> 2 } else { q1 };
        let s_q2 = if sq {
            (2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3
        } else {
            q2
        };
        let pick = |strong: i16, normal: i16, old: i16| {
            let v = if strong_edge { strong } else { normal };
            (if on { v } else { old }) as u8
        };
        r2[k] = pick(s_p2, p2, p2);
        r1[k] = pick(s_p1, n_p1, p1);
        r0[k] = pick(s_p0, n_p0, p0);
        q0r[k] = pick(s_q0, n_q0, q0);
        q1r[k] = pick(s_q1, n_q1, q1);
        q2r[k] = pick(s_q2, q2, q2);
    }
}
