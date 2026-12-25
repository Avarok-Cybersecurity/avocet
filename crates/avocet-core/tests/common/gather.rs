//! The neighbour derivations as the encoder made them before its context rows (design 23b.3
//! step 4): straight from the decision records of the macroblocks before the current one.
//! The neighbour window (`analysis::window`) must give the same values for every
//! macroblock; `walk` is how a driver walks it.

use avocet_core::analysis::window::abs_mvd;
use avocet_core::analysis::{LumaMode, MbCtx, MbDecision, MbEntries, NbRow, Window};
use avocet_core::entropy::{MbSummary, NbKind, NbMb, PartNb, SliceKind, SyntaxCtx};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::intra::modes::{ModeNb, block_at};

/// Walks `decisions` (consecutive macroblocks of whole-row slices, `ctx` giving each one's
/// context) as a driver does, handing each macroblock's window to `f` before storing its
/// entries; `coded` stores the slice coder's entries (with the residual fields).
pub fn walk(
    decisions: &[MbDecision],
    ctx: impl Fn(usize) -> MbCtx,
    coded: bool,
    mut f: impl FnMut(usize, &MbCtx, &Window),
) {
    let Some(first) = decisions.first().map(|_| ctx(0)) else {
        return;
    };
    let mut row = NbRow::new(first.mb_width);
    for (i, d) in decisions.iter().enumerate() {
        let c = ctx(i);
        f(i, &c, &row.window(&c));
        let mut e = MbEntries::of(d);
        if coded {
            e.coded(&MbSummary::of(d), d.is_i16x16());
        }
        row.store(c.mb_x, &e);
    }
}

/// Macroblocks A and B of `ctx`, when available; `before` holds the macroblocks before it,
/// back to at least its slice's first.
pub fn mb_a_b<'d>(before: &'d [MbDecision], ctx: &MbCtx) -> (Option<&'d MbDecision>, Option<&'d MbDecision>) {
    let n = before.len();
    (
        ctx.avail.a.then(|| &before[n - 1]),
        ctx.avail.b.then(|| &before[n - ctx.mb_width]),
    )
}

/// The modes of the four blocks left of the macroblock and of the four above it.
pub fn modes(before: &[MbDecision], ctx: &MbCtx) -> ([ModeNb; 4], [ModeNb; 4]) {
    let (a, b) = mb_a_b(before, ctx);
    let nb = |d: Option<&MbDecision>, blk: usize| match d.map(|d| &d.luma_mode) {
        None => ModeNb::UNAVAILABLE,
        Some(LumaMode::I4x4 { modes }) => ModeNb::mode(modes[blk]),
        Some(LumaMode::I8x8 { modes }) => ModeNb::mode(modes[blk / 4]),
        Some(_) => ModeNb::NOT_INTRA4X4,
    };
    (
        core::array::from_fn(|r| nb(a, block_at(3, r))),
        core::array::from_fn(|c| nb(b, block_at(c, 3))),
    )
}

/// The motion of list `list` around `ctx` (6.4.11.7).
pub fn motion(before: &[MbDecision], ctx: &MbCtx, list: usize) -> MotionNb {
    let (a, b) = mb_a_b(before, ctx);
    let (w, n) = (ctx.mb_width, before.len());
    let c = ctx.avail.c.then(|| &before[n - w + 1]);
    let d = ctx.avail.d.then(|| &before[n - w - 1]);
    let m = |d: &MbDecision, bx: usize, by: usize| d.bi_motion(bx, by).list(list);
    MotionNb {
        left: core::array::from_fn(|r| a.map(|d| m(d, 3, r))),
        top: core::array::from_fn(|k| b.map(|d| m(d, k, 3))),
        top_right: c.map(|d| m(d, 0, 3)),
        top_left: d.map(|d| m(d, 3, 3)),
    }
}

fn nb_mb(d: &MbDecision) -> NbMb {
    let s = MbSummary::of(d);
    NbMb {
        kind: match d.luma_mode {
            LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => NbKind::I4x4,
            LumaMode::I16x16 { .. } => NbKind::I16x16,
            LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. } => NbKind::Skip,
            LumaMode::BDirect { skip: false, .. } => NbKind::Direct,
            LumaMode::Inter(_) | LumaMode::BInter(_) => NbKind::Inter,
        },
        cbp_luma: s.cbp_luma,
        cbp_chroma: s.cbp_chroma,
        chroma_pred_mode: d.chroma_mode,
        luma_dc_coded: s.luma_dc_coded,
        chroma_dc_coded: s.chroma_dc_coded,
        transform_8x8: d.transform_8x8(),
    }
}

/// The partition of `d` covering 4x4 block (bx, by) (block units, raster).
fn part_of_block(d: &MbDecision, bx: usize, by: usize) -> PartNb {
    match &d.luma_mode {
        LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } | LumaMode::I16x16 { .. } => PartNb::Intra,
        LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. } => PartNb::Skip,
        LumaMode::Inter(p) => {
            let k = p.part.part_of(bx, by);
            PartNb::Inter {
                ref_idx: p.ref_idx[k],
                mvd: abs_mvd(p.mvd[k]),
            }
        }
        LumaMode::BDirect { skip: false, .. } => PartNb::OtherList,
        LumaMode::BInter(_) => part_of_block_list(d, 0, bx, by),
    }
}

/// The partition of `d` covering 4x4 block (bx, by), as list `list` sees it.
fn part_of_block_list(d: &MbDecision, list: usize, bx: usize, by: usize) -> PartNb {
    match &d.luma_mode {
        LumaMode::BInter(p) => match p.motion.list(list) {
            m if m.ref_idx >= 0 => PartNb::Inter {
                ref_idx: m.ref_idx as u8,
                mvd: abs_mvd(p.mvd[list]),
            },
            _ => PartNb::OtherList,
        },
        _ => part_of_block(d, bx, by),
    }
}

/// The list-1 partition of `d` at block (bx, by) in a B slice; `Unavailable` elsewhere.
fn list1(d: Option<&MbDecision>, bx: usize, by: usize, slice: SliceKind) -> PartNb {
    match (d, slice) {
        (Some(d), SliceKind::B { .. }) => part_of_block_list(d, 1, bx, by),
        _ => PartNb::Unavailable,
    }
}

/// The syntax context of `cur` at `ctx` in a slice of kind `slice`.
pub fn syntax(slice: SliceKind, before: &[MbDecision], cur: &MbDecision, ctx: &MbCtx) -> SyntaxCtx {
    let (a, b) = mb_a_b(before, ctx);
    let (sa, sb, sc) = (a.map(MbSummary::of), b.map(MbSummary::of), MbSummary::of(cur));
    let (left_modes, top_modes) = modes(before, ctx);
    let part =
        |d: Option<&MbDecision>, bx: usize, by: usize| d.map_or(PartNb::Unavailable, |d| part_of_block(d, bx, by));
    SyntaxCtx {
        slice,
        inter: !cur.is_intra(),
        left_modes,
        top_modes,
        luma_left: sa.map(|s| core::array::from_fn(|r| s.luma[block_at(3, r)])),
        luma_top: sb.map(|s| core::array::from_fn(|c| s.luma[block_at(c, 3)])),
        chroma_left: core::array::from_fn(|c| sa.map(|s| [s.chroma[c][1], s.chroma[c][3]])),
        chroma_top: core::array::from_fn(|c| sb.map(|s| [s.chroma[c][2], s.chroma[c][3]])),
        cur_luma: sc.luma,
        cur_chroma: sc.chroma,
        mb_a: a.map(nb_mb),
        mb_b: b.map(nb_mb),
        part_left: core::array::from_fn(|r| part(a, 3, r)),
        part_top: core::array::from_fn(|c| part(b, c, 3)),
        cur_part: core::array::from_fn(|i| part_of_block(cur, i % 4, i / 4)),
        part_left1: core::array::from_fn(|r| list1(a, 3, r, slice)),
        part_top1: core::array::from_fn(|c| list1(b, c, 3, slice)),
        cur_part1: core::array::from_fn(|i| list1(Some(cur), i % 4, i / 4, slice)),
    }
}
