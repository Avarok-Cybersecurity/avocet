//! The portable edge kernels, the reference for the SIMD ones of `avocet-simd` (contracts in
//! `avocet_simd::{DeblockLumaFn, DeblockChromaFn}`): an edge's sample sets gathered
//! lane-wise, filtered together by `filter::filter_lanes_tc` and stored back. Every sample
//! is read before any is written, so a window that does not fit its slice panics untouched.

use super::filter::filter_lanes_tc;
use avocet_simd::EdgeFilter;

/// Each lane's bS and tC0: lane k of a luma edge is in segment k / 4; lanes 0-7 (Cb) and
/// 8-15 (Cr) of a chroma edge in segment (k % 8) / 2.
fn lanes(e: &EdgeFilter, chroma: bool) -> ([u8; 16], [u8; 16]) {
    let seg = |k: usize| if chroma { (k % 8) / 2 } else { k / 4 };
    (
        core::array::from_fn(|k| e.bs[seg(k)]),
        core::array::from_fn(|k| e.tc0[seg(k)]),
    )
}

fn filter(s: &mut [[u8; 16]; 8], e: &EdgeFilter, chroma: bool) {
    let (bs, tc0) = lanes(e, chroma);
    filter_lanes_tc(s, &bs, &tc0, chroma, e.alpha, e.beta);
}

/// Horizontal luma edge: rows p3..q3 of 16 samples from `pix`.
pub fn luma_h(pix: &mut [u8], stride: usize, e: &EdgeFilter) {
    let mut s = [[0u8; 16]; 8];
    for (n, row) in s.iter_mut().enumerate() {
        row.copy_from_slice(&pix[n * stride..n * stride + 16]);
    }
    filter(&mut s, e, false);
    for (n, row) in s.iter().enumerate().take(7).skip(1) {
        pix[n * stride..n * stride + 16].copy_from_slice(row);
    }
}

/// Vertical luma edge: 16 rows of p3..q3 from `pix`.
pub fn luma_v(pix: &mut [u8], stride: usize, e: &EdgeFilter) {
    let mut s = [[0u8; 16]; 8];
    for k in 0..16 {
        let row: &[u8; 8] = pix[k * stride..k * stride + 8].try_into().expect("8 samples");
        for (set, &v) in s.iter_mut().zip(row) {
            set[k] = v;
        }
    }
    filter(&mut s, e, false);
    for k in 0..16 {
        let row = &mut pix[k * stride..k * stride + 8];
        for (v, set) in row[1..7].iter_mut().zip(&s[1..7]) {
            *v = set[k];
        }
    }
}

/// Horizontal chroma edge of both planes: rows p1..q1 of 8 samples from `cb` and `cr`
/// (samples p3, p2, q2 and q3, which chroma filtering never reads, held at 0).
pub fn chroma_h(cb: &mut [u8], cr: &mut [u8], stride: usize, e: &EdgeFilter) {
    let mut s = [[0u8; 16]; 8];
    for (c, plane) in [&*cb, &*cr].into_iter().enumerate() {
        for r in 0..4 {
            s[2 + r][8 * c..8 * c + 8].copy_from_slice(&plane[r * stride..r * stride + 8]);
        }
    }
    filter(&mut s, e, true);
    for (c, plane) in [cb, cr].into_iter().enumerate() {
        for r in 1..3 {
            plane[r * stride..r * stride + 8].copy_from_slice(&s[2 + r][8 * c..8 * c + 8]);
        }
    }
}

/// Vertical chroma edge of both planes: 8 rows of p1..q1 from `cb` and `cr`.
pub fn chroma_v(cb: &mut [u8], cr: &mut [u8], stride: usize, e: &EdgeFilter) {
    let mut s = [[0u8; 16]; 8];
    for (c, plane) in [&*cb, &*cr].into_iter().enumerate() {
        for k in 0..8 {
            for (n, &v) in plane[k * stride..k * stride + 4].iter().enumerate() {
                s[2 + n][8 * c + k] = v;
            }
        }
    }
    filter(&mut s, e, true);
    for (c, plane) in [cb, cr].into_iter().enumerate() {
        for k in 0..8 {
            plane[k * stride + 1] = s[3][8 * c + k];
            plane[k * stride + 2] = s[4][8 * c + k];
        }
    }
}
