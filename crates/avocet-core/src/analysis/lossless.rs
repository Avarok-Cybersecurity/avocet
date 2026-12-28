//! Lossless macroblocks (TransformBypassModeFlag 1, 8.5.15): the levels are the prediction
//! residual itself, differenced along the prediction direction for vertical and horizontal
//! modes, so the constructed samples equal the source and the neighbours of every block are
//! source samples. Modes are chosen by the sum of absolute coded values, a direct proxy for
//! the CAVLC bits; no transform, quantiser or reconstruction pass runs.

use super::cost::{I4X4_MB_BITS, I8X8_MB_BITS, I16X16_MB_BITS, chroma_mode_bits, i4x4_mode_bits};
use super::decision::{LumaMode, MbHead};
use super::luma4::block_edges;
use super::luma8::{block_edges8, take8};
use super::neighbours::Neighbours;
use super::state::{MbPixels, MbState, SourceMb, level16};
use super::{block::take4, chroma, luma16};
use crate::inter::Mv;
use crate::intra::chroma as cpred;
use crate::intra::modes::{block_at, block_neighbour_modes, block_origin, block8_neighbour_modes, predicted_mode};
use crate::intra::{pred4x4, pred8x8, pred16x16};
use crate::transform::bypass;
use crate::transform::scan::{significant, significant8};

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

/// The cheapest coding of the luma in one Intra type, its residual as `Levels::luma` holds
/// it (an Intra_16x16 block's DC still in its entry 0).
struct Luma {
    mode: LumaMode,
    cost: u32,
    levels: [[i16; 16]; 16],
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
    Luma {
        mode: LumaMode::I16x16 { mode },
        cost: cost + I16X16_MB_BITS,
        levels: core::array::from_fn(|blk| {
            let (xo, yo) = block_origin(blk);
            core::array::from_fn(|k| level16(r[(yo + k / 4) * 16 + xo + k % 4]))
        }),
    }
}

fn intra4(nb: &Neighbours, src: &[u8; 256]) -> Luma {
    let (mut modes, mut levels, mut cost) = ([0u8; 16], [[0; 16]; 16], I4X4_MB_BITS);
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
        (modes[blk], levels[blk], cost) = (mode, r.map(level16), cost + c);
    }
    Luma {
        mode: LumaMode::I4x4 { modes },
        cost,
        levels,
    }
}

fn intra8(nb: &Neighbours, src: &[u8; 256]) -> Luma {
    let (mut modes, mut levels, mut cost) = ([0u8; 4], [[0i16; 16]; 16], I8X8_MB_BITS);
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
        levels.as_flattened_mut()[64 * b8..64 * b8 + 64].copy_from_slice(&r.map(level16));
    }
    Luma {
        mode: LumaMode::I8x8 { modes },
        cost,
        levels,
    }
}

/// Chroma: one mode for both components; horizontal (1) and vertical (2) take 8.5.15 with
/// horPredFlag = 2 - intra_chroma_pred_mode over the whole 8x8 component. Returns the mode
/// and the residuals.
fn chroma(nb: &Neighbours, src: [&[u8; 64]; 2]) -> (u8, [[i32; 64]; 2]) {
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
    (mode, r)
}

/// The levels of a bypassed macroblock into `out`, whose head has its type: each separate DC
/// taken out of its block's entry 0 (8.5.11.1, 8.5.15), the map, and the source as the
/// constructed samples.
fn put(src: &MbPixels, luma: &[[i16; 16]; 16], chroma: &[[i32; 64]; 2], out: &mut MbState) {
    let MbState {
        head, levels, recon, ..
    } = out;
    let map = &mut head.map;
    levels.luma = *luma;
    match head.luma_mode {
        LumaMode::I8x8 { .. } => {
            let blocks = luma.as_flattened().as_chunks::<64>().0;
            for (map, block) in map.luma.as_chunks_mut::<4>().0.iter_mut().zip(blocks) {
                *map = significant8(block);
            }
        }
        LumaMode::I16x16 { .. } => {
            levels.luma_dc = core::array::from_fn(|i| luma[block_at(i % 4, i / 4)][0]);
            map.luma_dc = significant(&levels.luma_dc);
            map.luma = luma.map(|b| significant(&b) & !1);
        }
        _ => map.luma = luma.map(|b| significant(&b)),
    }
    for b in 0..8 {
        let (c, blk) = (b / 4, b % 4);
        let (bx, by) = (4 * (blk % 2), 4 * (blk / 2));
        let block = core::array::from_fn(|k| level16(chroma[c][(by + k / 4) * 8 + bx + k % 4]));
        (levels.chroma[b], levels.chroma_dc[c][blk]) = (block, block[0]);
        map.chroma[b] = significant(&block) & !1;
        map.chroma_dc[c] |= u8::from(block[0] != 0) << blk;
    }
    *recon = src.clone();
}

/// A lossless inter macroblock: the levels are the motion-compensated residual, with no
/// differencing (8.5.15 applies to intra prediction only), and the samples are the source.
/// The caller names the macroblock afterwards; `out`'s map is complete.
pub fn inter(src: &MbPixels, pred: &MbPixels, out: &mut MbState) {
    let luma = core::array::from_fn(|blk| {
        let (xo, yo) = block_origin(blk);
        let r = coded(&take4(&src.y, 16, xo, yo), &take4(&pred.y, 16, xo, yo), 4, None).0;
        r.map(level16)
    });
    let r = [(&src.cb, &pred.cb), (&src.cr, &pred.cr)].map(|(s, p)| coded(s, p, 8, None).0);
    out.head = MbHead::new(LumaMode::PSkip { mv: Mv::ZERO }, 0, 0);
    put(src, &luma, &r, out);
}

pub fn analyse(nb: &Neighbours, src: &SourceMb, intra4x4: bool, intra8x8: bool, out: &mut MbState) {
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
    let (mode, r) = chroma(nb, [&src.cb, &src.cr]);
    out.head = MbHead::new(best.mode, mode, nb.ctx.qp);
    put(src, &best.levels, &r, out);
}
