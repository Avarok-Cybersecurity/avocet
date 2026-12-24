//! macroblock_layer() for I, P and B macroblocks (7.3.5, 7.3.5.1, 7.3.5.2, 7.3.5.3) with the
//! skip signalling of slice_data() (7.3.4), written once for every entropy coder. An 8x8
//! block goes to the writer as its 64 levels (`MbDecision::luma8x8`); CABAC codes them as
//! one block, CAVLC as the four interleaved lists of 7.3.5.3.1.

use super::summary::MbSummary;
use super::writer::{BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind, SyntaxCtx};
use crate::analysis::decision::{BPred, InterPred, LumaMode, MbDecision};
use crate::inter::Partition;
use crate::intra::modes::{block_neighbour_modes, block8_neighbour_modes, mode_syntax, predicted_mode};

pub fn intra_pred_syntax(d: &MbDecision, ctx: &SyntaxCtx) -> IntraPredSyntax {
    let luma4x4 = match d.luma_mode {
        LumaMode::I4x4 { modes } => Some(core::array::from_fn(|blk| {
            let (a, b) = block_neighbour_modes(blk, &modes, &ctx.left_modes, &ctx.top_modes);
            mode_syntax(modes[blk], predicted_mode(a, b))
        })),
        _ => None,
    };
    let luma8x8 = match d.luma_mode {
        LumaMode::I8x8 { modes } => Some(core::array::from_fn(|b8| {
            let (a, b) = block8_neighbour_modes(b8, &modes, &ctx.left_modes, &ctx.top_modes);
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

/// The slice's picture parameters that shape the macroblock syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbLayerCfg {
    pub transform_8x8_mode: bool,
}

/// Writes one macroblock. `qp_delta` is QPY minus QPY,PRED (7.4.5); the caller keeps
/// QPY,PRED, and a macroblock that codes no mb_qp_delta must have `qp_delta` 0. `sum` is
/// `MbSummary::of(d)`.
pub fn write<W: EntropyWriter>(
    d: &MbDecision,
    sum: &MbSummary,
    ctx: &SyntaxCtx,
    w: &mut W,
    cfg: MbLayerCfg,
    qp_delta: i8,
    last_in_slice: bool,
) {
    assert!(
        cfg.transform_8x8_mode || !d.transform_8x8(),
        "Intra_8x8 needs transform_8x8_mode_flag"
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
        LumaMode::Inter(p) => {
            w.mb_type(ctx, MbType::P(p.part));
            false
        }
        LumaMode::BDirect { skip: false, .. } => {
            w.mb_type(ctx, MbType::B(0));
            false
        }
        LumaMode::BInter(p) => {
            w.mb_type(ctx, MbType::B(p.mb_type()));
            false
        }
        LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. } => {
            unreachable!("a skipped macroblock has no macroblock_layer")
        }
    };
    match &d.luma_mode {
        LumaMode::Inter(p) => inter_pred(p, ctx, w),
        LumaMode::BInter(p) => b_pred(p, ctx, w),
        LumaMode::BDirect { .. } => {}
        _ => w.intra_pred(ctx, &intra_pred_syntax(d, ctx)),
    }
    if !i16 {
        w.cbp(ctx, cbp_l, cbp_c);
    }
    // An inter macroblock's partitions are all 8x8 or larger (B_Direct_16x16 with
    // direct_8x8_inference_flag 1): it codes its 4x4 transform choice.
    if !d.is_intra() && cfg.transform_8x8_mode && cbp_l > 0 {
        w.transform_8x8_flag(ctx, false);
    }
    if MbDecision::codes_qp_delta_of(i16, cbp_l, cbp_c) {
        w.qp_delta(ctx, qp_delta);
    } else {
        assert!(qp_delta == 0, "a macroblock without mb_qp_delta keeps QPY,PRED");
    }
    if i16 {
        w.residual(ctx, BlockCat::LumaDc, 0, &d.luma_dc);
    }
    for b8 in (0..4).filter(|&b8| d.transform_8x8() && cbp_l & (1 << b8) != 0) {
        w.residual(ctx, BlockCat::Luma8x8, b8 as u8, &d.luma8x8(b8));
    }
    for (blk, levels) in d.luma.iter().enumerate().filter(|_| !d.transform_8x8()) {
        if cbp_l & (1 << (blk / 4)) != 0 {
            let (cat, coeffs) = if i16 {
                (BlockCat::LumaAc, &levels[1..])
            } else {
                (BlockCat::Luma4x4, &levels[..])
            };
            w.residual(ctx, cat, blk as u8, coeffs);
        }
    }
    if cbp_c & 3 != 0 {
        for comp in 0..2 {
            w.residual(ctx, BlockCat::ChromaDc { comp }, 0, &d.chroma_dc[usize::from(comp)]);
        }
    }
    if cbp_c & 2 != 0 {
        for comp in 0..2u8 {
            for blk in 0..4u8 {
                let coeffs = &d.chroma_ac[usize::from(comp)][usize::from(blk)][1..];
                w.residual(ctx, BlockCat::ChromaAc { comp }, blk, coeffs);
            }
        }
    }
    w.end_mb(last_in_slice);
}
