//! macroblock_layer() for I, P and B macroblocks (7.3.5, 7.3.5.1, 7.3.5.2, 7.3.5.3) with the
//! skip signalling of slice_data() (7.3.4), written once for every entropy coder. An 8x8
//! block goes to the writer as its 64 levels (`Levels::luma`); CABAC codes them as
//! one block, CAVLC as the four interleaved lists of 7.3.5.3.1.

use super::ctx::SyntaxCtx;
use super::summary::MbSummary;
use super::writer::{Block, BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind};
use crate::analysis::MbState;
use crate::analysis::decision::{BPred, InterPred, LumaMode, MbHead};
use crate::inter::Partition;
use crate::intra::modes::{block_neighbour_modes, block8_neighbour_modes, mode_syntax, predicted_mode};
use crate::transform::scan::{ORDER4, ORDER8, interleave};

pub fn intra_pred_syntax(d: &MbHead, ctx: &SyntaxCtx) -> IntraPredSyntax {
    let (left, top) = (ctx.left_modes(), ctx.top_modes());
    let luma4x4 = match d.luma_mode {
        LumaMode::I4x4 { modes } => Some(core::array::from_fn(|blk| {
            let (a, b) = block_neighbour_modes(blk, &modes, &left, &top);
            mode_syntax(modes[blk], predicted_mode(a, b))
        })),
        _ => None,
    };
    let luma8x8 = match d.luma_mode {
        LumaMode::I8x8 { modes } => Some(core::array::from_fn(|b8| {
            let (a, b) = block8_neighbour_modes(b8, &modes, &left, &top);
            mode_syntax(modes[b8], predicted_mode(a, b))
        })),
        _ => None,
    };
    IntraPredSyntax {
        luma4x4,
        luma8x8,
        chroma: d.chroma_mode,
    }
}

/// mb_pred() of an inter macroblock (7.3.5.1) or sub_mb_pred() of a P_8x8 one (7.3.5.2).
fn inter_pred<W: EntropyWriter>(p: &InterPred, ctx: &SyntaxCtx, w: &mut W) {
    let n = p.part.count() as u8;
    if p.part == Partition::P8x8 {
        (0..4).for_each(|part| w.sub_mb_type(ctx, part, 0));
    }
    if let SliceKind::P { num_ref_idx_active } = ctx.slice
        && num_ref_idx_active > 1
    {
        (0..n).for_each(|part| w.ref_idx(ctx, 0, part, p.ref_idx[usize::from(part)]));
    }
    (0..n).for_each(|part| w.mvd(ctx, 0, part, p.mvd[usize::from(part)]));
}

/// mb_pred() of a B_L0_16x16, B_L1_16x16 or B_Bi_16x16 macroblock (7.3.5.1): the reference
/// indices of the lists it uses, then their vector differences.
fn b_pred<W: EntropyWriter>(p: &BPred, ctx: &SyntaxCtx, w: &mut W) {
    let used = |list: usize| p.motion.list(list).ref_idx >= 0;
    for list in (0..2u8).filter(|&l| used(usize::from(l)) && ctx.slice.active_refs(l) > 1) {
        w.ref_idx(ctx, list, 0, p.motion.list(usize::from(list)).ref_idx as u8);
    }
    for list in (0..2u8).filter(|&l| used(usize::from(l))) {
        w.mvd(ctx, list, 0, p.mvd[usize::from(list)]);
    }
}

/// mb_type and the motion of the inter macroblock `mode`, which is not skipped.
pub fn motion<W: EntropyWriter>(mode: &LumaMode, ctx: &SyntaxCtx, w: &mut W) {
    match mode {
        LumaMode::Inter(p) => {
            w.mb_type(ctx, MbType::P(p.part));
            inter_pred(p, ctx, w);
        }
        LumaMode::BInter(p) => {
            w.mb_type(ctx, MbType::B(p.mb_type()));
            b_pred(p, ctx, w);
        }
        LumaMode::BDirect { skip: false, .. } => w.mb_type(ctx, MbType::B(0)),
        _ => unreachable!("neither a skipped nor an intra macroblock codes motion"),
    }
}

/// The slice's picture parameters that shape the macroblock syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbLayerCfg {
    pub transform_8x8_mode: bool,
}

/// ChromaDCLevel's levels are stored in coding order.
static ORDER_DC: [u8; 4] = [0, 1, 2, 3];

/// Writes one macroblock from its state. `qp_delta` is QPY minus QPY,PRED (7.4.5); the
/// caller keeps QPY,PRED, and a macroblock that codes no mb_qp_delta must have `qp_delta` 0.
/// `sum` is `MbSummary::of(&mb.head)`.
pub fn write<W: EntropyWriter>(
    mb: &MbState,
    sum: &MbSummary,
    ctx: &SyntaxCtx,
    w: &mut W,
    cfg: MbLayerCfg,
    qp_delta: i8,
    last_in_slice: bool,
) {
    let (d, l) = (&mb.head, &mb.levels);
    assert!(
        cfg.transform_8x8_mode || !d.transform_8x8(),
        "the 8x8 transform needs transform_8x8_mode_flag"
    );
    if ctx.slice != SliceKind::I {
        let skipped = d.is_skip();
        w.skip(ctx, skipped);
        if skipped {
            assert!(qp_delta == 0, "a skipped macroblock keeps QPY,PRED");
            w.end_mb(last_in_slice);
            return;
        }
    }
    let (cbp_l, cbp_c) = (sum.cbp_luma, sum.cbp_chroma);
    let i16 = match d.luma_mode {
        LumaMode::I16x16 { mode } => {
            w.mb_type(
                ctx,
                MbType::I16x16 {
                    pred_mode: mode,
                    cbp_luma: cbp_l,
                    cbp_chroma: cbp_c,
                },
            );
            true
        }
        LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => {
            w.mb_type(ctx, MbType::I4x4);
            if cfg.transform_8x8_mode {
                w.transform_8x8_flag(ctx, d.transform_8x8());
            }
            false
        }
        LumaMode::Inter(_) | LumaMode::BInter(_) | LumaMode::BDirect { .. } | LumaMode::PSkip { .. } => {
            motion(&d.luma_mode, ctx, w);
            false
        }
    };
    if d.is_intra() {
        w.intra_pred(ctx, &intra_pred_syntax(d, ctx));
    }
    if !i16 {
        w.cbp(ctx, cbp_l, cbp_c);
    }
    // An inter macroblock's partitions are all 8x8 or larger (B_Direct_16x16 with
    // direct_8x8_inference_flag 1): it codes its transform choice.
    if !d.is_intra() && cfg.transform_8x8_mode && cbp_l > 0 {
        w.transform_8x8_flag(ctx, d.transform_8x8());
    }
    if MbHead::codes_qp_delta_of(i16, cbp_l, cbp_c) {
        w.qp_delta(ctx, qp_delta);
    } else {
        assert!(qp_delta == 0, "a macroblock without mb_qp_delta keeps QPY,PRED");
    }
    let map = &d.map;
    let whole = |levels, sig: u16| Block {
        levels,
        order: &ORDER4,
        sig: u64::from(sig),
    };
    // Lists whose block has a separate DC start at scan index 1.
    let ac = |levels, sig: u16| Block {
        levels,
        order: &ORDER4[1..],
        sig: u64::from(sig >> 1),
    };
    if i16 {
        w.residual(ctx, BlockCat::LumaDc, 0, whole(&l.luma_dc, map.luma_dc));
    }
    for b8 in (0..4).filter(|b8| cbp_l >> b8 & 1 != 0) {
        let blocks = 4 * b8..4 * b8 + 4;
        if d.transform_8x8() {
            let block = Block {
                levels: l.luma[blocks.clone()].as_flattened(),
                order: &ORDER8,
                sig: interleave(core::array::from_fn(|k| map.luma[4 * b8 + k])),
            };
            w.residual(ctx, BlockCat::Luma8x8, b8 as u8, block);
            continue;
        }
        for blk in blocks {
            let (levels, sig) = (&l.luma[blk], map.luma[blk]);
            if i16 {
                w.residual(ctx, BlockCat::LumaAc, blk as u8, ac(levels, sig));
            } else {
                w.residual(ctx, BlockCat::Luma4x4, blk as u8, whole(levels, sig));
            }
        }
    }
    if cbp_c != 0 {
        for comp in 0..2u8 {
            let c = usize::from(comp);
            let block = Block {
                levels: &l.chroma_dc[c],
                order: &ORDER_DC,
                sig: u64::from(map.chroma_dc[c]),
            };
            w.residual(ctx, BlockCat::ChromaDc { comp }, 0, block);
        }
    }
    if cbp_c == 2 {
        for b in 0..8u8 {
            let (levels, sig) = (&l.chroma[usize::from(b)], map.chroma[usize::from(b)]);
            w.residual(ctx, BlockCat::ChromaAc { comp: b / 4 }, b % 4, ac(levels, sig));
        }
    }
    w.end_mb(last_in_slice);
}
