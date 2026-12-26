//! Lossless macroblocks (TransformBypassModeFlag 1, 8.5.15): the levels are the prediction
//! residual itself, differenced along the prediction direction for vertical and horizontal
//! modes, so the constructed samples equal the source and the neighbours of every block are
//! source samples. Modes are chosen by the sum of absolute coded values, a direct proxy for
//! the CAVLC bits; no transform, quantiser or reconstruction pass runs.

use super::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, chroma_mode_bits, i4x4_mode_bits};
use super::counts::LevelCounts;
use super::decision::{LumaMode, MbDecision, MbOutcome, MbPixels, SourceMb};
use super::inter_code::InterCoded;
use super::luma4::block_edges;
use super::luma8::{block_edges8, take8};
use super::neighbours::Neighbours;
use super::{block::take4, chroma, luma16};
use crate::intra::chroma as cpred;
use crate::intra::modes::{block_at, block_neighbour_modes, block_origin, block8_neighbour_modes, predicted_mode};
use crate::intra::{pred4x4, pred8x8, pred16x16};
use crate::transform::{bypass, scan};

/// Residual of an `n` x `n` block with the 8.5.15 differencing for vertical (0) and
/// horizontal (1) luma modes, and its cost.
fn coded<const N: usize>(src: &[u8; N], pred: &[u8; N], n: usize, dpcm: Option<bool>) -> ([i32; N], u32) {
    let mut r: [i32; N] = core::array::from_fn(|k| i32::from(src[k]) - i32::from(pred[k]));
    if let Some(horizontal) = dpcm {
        bypass::difference(&mut r, n, horizontal);
    }
    let cost = r.iter().map(|v| v.unsigned_abs()).sum();
    (r, cost)
}

/// Vertical and horizontal luma modes (0 and 1 in all three Intra types) take 8.5.15.
fn luma_dpcm(mode: u8) -> Option<bool> {
    (mode < 2).then_some(mode == 1)
}

/// Splits a 4x4 raster residual into its zig-zag list.
fn list4(r: &[i32; 16]) -> [i32; 16] {
    scan::scan(r)
}

struct Luma {
    mode: LumaMode,
    cost: u32,
    dc: [i32; 16],
    levels: [[i32; 16]; 16],
}

fn intra16(nb: &Neighbours, src: &[u8; 256]) -> Luma {
    let e = luma16::edges(nb);
    let (mode, r, cost) = (0..4)
        .filter(|&m| pred16x16::allowed(m, &e))
        .map(|m| {
            let (r, c) = coded(src, &pred16x16::predict(m, &e), 16, luma_dpcm(m));
            (m, r, c)
        })
        .min_by_key(|t| t.2)
        .expect("Intra_16x16 DC is always allowed");
    let (mut dc, mut levels) = ([0i32; 16], [[0i32; 16]; 16]);
    for (raster, dc) in dc.iter_mut().enumerate() {
        let (bx, by) = (raster % 4, raster / 4);
        let mut list = list4(&core::array::from_fn(|k| r[(4 * by + k / 4) * 16 + 4 * bx + k % 4]));
        (*dc, list[0]) = (list[0], 0);
        levels[block_at(bx, by)] = list;
    }
    Luma {
        mode: LumaMode::I16x16 { mode },
        cost: cost + I16X16_MB_BITS,
        dc: scan::scan(&dc),
        levels,
    }
}

fn intra4(nb: &Neighbours, src: &[u8; 256]) -> Luma {
    let (mut modes, mut levels, mut cost) = ([0u8; 16], [[0i32; 16]; 16], I4X4_MB_BITS);
    for blk in 0..16 {
        let (xo, yo) = block_origin(blk);
        let e = block_edges(blk, src, nb);
        let (a, b) = block_neighbour_modes(blk, &modes, &nb.left_modes, &nb.top_modes);
        let predicted = predicted_mode(a, b);
        let s = take4(src, 16, xo, yo);
        let (mode, r, c) = (0..9)
            .filter(|&m| pred4x4::allowed(m, &e))
            .map(|m| {
                let (r, c) = coded(&s, &pred4x4::predict(m, &e), 4, luma_dpcm(m));
                (m, r, c + i4x4_mode_bits(m == predicted))
            })
            .min_by_key(|t| t.2)
            .expect("Intra_4x4 DC is always allowed");
        (modes[blk], levels[blk], cost) = (mode, list4(&r), cost + c);
    }
    Luma {
        mode: LumaMode::I4x4 { modes },
        cost,
        dc: [0; 16],
        levels,
    }
}

fn intra8(nb: &Neighbours, src: &[u8; 256]) -> Luma {
    let (mut modes, mut levels, mut cost) = ([0u8; 4], [[0i32; 16]; 16], I8X8_MB_BITS);
    for b8 in 0..4 {
        let e = block_edges8(b8, src, nb);
        let f = pred8x8::filter(&e);
        let (a, b) = block8_neighbour_modes(b8, &modes, &nb.left_modes, &nb.top_modes);
        let predicted = predicted_mode(a, b);
        let s = take8(src, b8);
        let (mode, r, c) = (0..9)
            .filter(|&m| pred8x8::allowed(m, &e))
            .map(|m| {
                let (r, c) = coded(&s, &pred8x8::predict(m, &f), 8, luma_dpcm(m));
                (m, r, c + i4x4_mode_bits(m == predicted))
            })
            .min_by_key(|t| t.2)
            .expect("Intra_8x8 DC is always allowed");
        (modes[b8], cost) = (mode, cost + c);
        for (k, list) in scan::interleave8x8(&scan::scan8(&r)).into_iter().enumerate() {
            levels[4 * b8 + k] = list;
        }
    }
    Luma {
        mode: LumaMode::I8x8 { modes },
        cost,
        dc: [0; 16],
        levels,
    }
}

/// Chroma: one mode for both components; horizontal (1) and vertical (2) take 8.5.15 with
/// horPredFlag = 2 - intra_chroma_pred_mode over the whole 8x8 component.
struct Chroma {
    mode: u8,
    dc: [[i32; 4]; 2],
    ac: [[[i32; 16]; 4]; 2],
}

fn chroma(nb: &Neighbours, src: [&[u8; 64]; 2]) -> Chroma {
    let e = [chroma::edges(nb, 0), chroma::edges(nb, 1)];
    let dpcm = |m: u8| matches!(m, cpred::HORIZONTAL | cpred::VERTICAL).then_some(m == cpred::HORIZONTAL);
    let (mode, r, _) = (0..4)
        .filter(|&m| cpred::allowed(m, &e[0]))
        .map(|m| {
            let r = [0, 1].map(|c| coded(src[c], &cpred::predict(m, &e[c]), 8, dpcm(m)));
            (m, [r[0].0, r[1].0], r[0].1 + r[1].1 + chroma_mode_bits(m))
        })
        .min_by_key(|t| t.2)
        .expect("intra chroma DC is always allowed");
    let (dc, ac) = chroma_lists(&r);
    Chroma { mode, dc, ac }
}

/// The chroma DC and AC lists of a bypassed 8x8 residual per component (8.5.11.1, 8.5.15).
fn chroma_lists(r: &[[i32; 64]; 2]) -> ([[i32; 4]; 2], [[[i32; 16]; 4]; 2]) {
    let (mut dc, mut ac) = ([[0i32; 4]; 2], [[[0i32; 16]; 4]; 2]);
    for c in 0..2 {
        for blk in 0..4 {
            let (bx, by) = (4 * (blk % 2), 4 * (blk / 2));
            let mut list = list4(&core::array::from_fn(|k| r[c][(by + k / 4) * 8 + bx + k % 4]));
            (dc[c][blk], list[0]) = (list[0], 0);
            ac[c][blk] = list;
        }
    }
    (dc, ac)
}

/// A lossless inter macroblock: the levels are the motion-compensated residual, with no
/// differencing (8.5.15 applies to intra prediction only), and the samples are the source.
pub fn inter(src: &MbPixels, pred: &MbPixels) -> InterCoded {
    let luma = core::array::from_fn(|blk| {
        let (xo, yo) = block_origin(blk);
        coded(&take4(&src.y, 16, xo, yo), &take4(&pred.y, 16, xo, yo), 4, None).0
    });
    let r = [(&src.cb, &pred.cb), (&src.cr, &pred.cr)].map(|(s, p)| coded(s, p, 8, None).0);
    let (dc_levels, ac_levels) = chroma_lists(&r);
    let luma = luma.map(|r| list4(&r));
    let counts = LevelCounts::of(&[0; 16], &luma, &dc_levels, &ac_levels);
    InterCoded {
        luma,
        counts,
        chroma: chroma::Chroma {
            mode: 0,
            dc_levels,
            ac_levels,
            ac_counts: counts.chroma,
            recon: [src.cb, src.cr],
        },
        recon: src.clone(),
    }
}

pub fn analyse(nb: &Neighbours, src: &SourceMb, intra4x4: bool, intra8x8: bool) -> MbOutcome {
    let mut best = intra16(nb, &src.y);
    for luma in [
        intra4x4.then(|| intra4(nb, &src.y)),
        intra8x8.then(|| intra8(nb, &src.y)),
    ]
    .into_iter()
    .flatten()
    {
        if luma.cost < best.cost {
            best = luma;
        }
    }
    let chroma = chroma(nb, [&src.cb, &src.cr]);
    let decision = MbDecision {
        luma_mode: best.mode,
        chroma_mode: chroma.mode,
        qp: nb.ctx.qp,
        luma_dc: best.dc,
        luma: best.levels,
        chroma_dc: chroma.dc,
        chroma_ac: chroma.ac,
        counts: LevelCounts::default(),
    }
    .recounted();
    MbOutcome {
        decision,
        recon: src.clone(),
    }
}
