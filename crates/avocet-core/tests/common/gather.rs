//! The neighbour derivations as the encoder made them before its context rows (design 23b.3
//! step 4): straight from the heads of the macroblocks before the current one.
//! The neighbour window (`analysis::window`) must give the same values for every
//! macroblock; `walk` is how a driver walks it.

use super::state::bi_motion;
use avocet_core::analysis::window::abs_mvd;
use avocet_core::analysis::{LumaMode, MbCtx, MbEntries, MbHead, NbRow, Window};
use avocet_core::entropy::{MbSummary, NbKind, NbMb, PartNb, SliceKind, SyntaxCtx};
use avocet_core::inter::mvpred::MotionNb;
use avocet_core::intra::modes::{ModeNb, block_at};

/// Walks `heads` (consecutive macroblocks of whole-row slices, `ctx` giving each one's
/// context) as a driver does, handing each macroblock's window to `f` before storing its
/// entries; `coded` stores the slice coder's entries (with the residual fields).
pub fn walk(heads: &[MbHead], ctx: impl Fn(usize) -> MbCtx, coded: bool, mut f: impl FnMut(usize, &MbCtx, &Window)) {
    let Some(first) = heads.first().map(|_| ctx(0)) else {
        return;
    };
    let mut row = NbRow::new(first.mb_width);
    for (i, d) in heads.iter().enumerate() {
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
pub fn mb_a_b<'d>(before: &'d [MbHead], ctx: &MbCtx) -> (Option<&'d MbHead>, Option<&'d MbHead>) {
    let n = before.len();
    (
        ctx.avail.a.then(|| &before[n - 1]),
        ctx.avail.b.then(|| &before[n - ctx.mb_width]),
    )
}

/// The modes of the four blocks left of the macroblock and of the four above it.
pub fn modes(before: &[MbHead], ctx: &MbCtx) -> ([ModeNb; 4], [ModeNb; 4]) {
    let (a, b) = mb_a_b(before, ctx);
    let nb = |d: Option<&MbHead>, blk: usize| match d.map(|d| &d.luma_mode) {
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
pub fn motion(before: &[MbHead], ctx: &MbCtx, list: usize) -> MotionNb {
    let (a, b) = mb_a_b(before, ctx);
    let (w, n) = (ctx.mb_width, before.len());
    let c = ctx.avail.c.then(|| &before[n - w + 1]);
    let d = ctx.avail.d.then(|| &before[n - w - 1]);
    let m = |d: &MbHead, bx: usize, by: usize| bi_motion(d, bx, by).list(list);
    MotionNb {
        left: core::array::from_fn(|r| a.map(|d| m(d, 3, r))),
        top: core::array::from_fn(|k| b.map(|d| m(d, k, 3))),
        top_right: c.map(|d| m(d, 0, 3)),
        top_left: d.map(|d| m(d, 3, 3)),
    }
}

fn nb_mb(d: &MbHead) -> NbMb {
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
fn part_of_block(d: &MbHead, bx: usize, by: usize) -> PartNb {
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
fn part_of_block_list(d: &MbHead, list: usize, bx: usize, by: usize) -> PartNb {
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
fn list1(d: Option<&MbHead>, bx: usize, by: usize, slice: SliceKind) -> PartNb {
    match (d, slice) {
        (Some(d), SliceKind::B { .. }) => part_of_block_list(d, 1, bx, by),
        _ => PartNb::Unavailable,
    }
}

/// Every value the entropy coders derive contexts from: TotalCoeff of blocks (`None` when
/// their macroblock is not available), modes, macroblocks A and B, and partitions by list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Derived {
    pub slice: SliceKind,
    pub inter: bool,
    pub left_modes: [ModeNb; 4],
    pub top_modes: [ModeNb; 4],
    pub luma_left: Option<[u8; 4]>,
    pub luma_top: Option<[u8; 4]>,
    pub chroma_left: [Option<[u8; 2]>; 2],
    pub chroma_top: [Option<[u8; 2]>; 2],
    /// By raster position, without the last block, which is no block's neighbour.
    pub cur_luma: [u8; 15],
    pub cur_chroma: [[u8; 3]; 2],
    pub mb_a: Option<NbMb>,
    pub mb_b: Option<NbMb>,
    /// By list (list 1 in B slices only); the current macroblock's as `cur_luma`.
    pub part_left: [[PartNb; 4]; 2],
    pub part_top: [[PartNb; 4]; 2],
    pub cur_part: [[PartNb; 15]; 2],
}

/// What the coders' context gives for each of them, through the neighbour each block or
/// partition asks for.
pub fn read(c: &SyntaxCtx) -> Derived {
    let b = matches!(c.slice, SliceKind::B { .. });
    let known = |n: u8| (n != 0x80).then_some(n);
    let row = |n: [u8; 4]| known(n[0]).map(|_| n);
    let pair = |n: [u8; 2]| known(n[0]).map(|_| n);
    let luma = |bx: usize, by: usize| c.luma_neighbours(block_at(bx, by));
    // Block i is A of the one right of it, or in the last column B of the one below.
    let inside = |i: usize| (i % 4 < 3, (i % 4 + 1, i / 4), (3, i / 4 + 1));
    let part = |l: u8, bx: usize, by: usize| {
        if l == 0 || b {
            c.part_neighbours(l, bx, by)
        } else {
            (PartNb::Unavailable, PartNb::Unavailable)
        }
    };
    Derived {
        slice: c.slice,
        inter: c.inter,
        left_modes: c.left_modes(),
        top_modes: c.top_modes(),
        luma_left: row(core::array::from_fn(|r| luma(0, r).0)),
        luma_top: row(core::array::from_fn(|k| luma(k, 0).1)),
        chroma_left: [0, 1].map(|comp| pair([0, 2].map(|k| c.chroma_neighbours(comp, k).0))),
        chroma_top: [0, 1].map(|comp| pair([0, 1].map(|k| c.chroma_neighbours(comp, k).1))),
        cur_luma: core::array::from_fn(|i| match inside(i) {
            (true, (x, y), _) => luma(x, y).0,
            (false, _, (x, y)) => luma(x, y).1,
        }),
        cur_chroma: [0, 1].map(|comp| {
            let n = |k| c.chroma_neighbours(comp, k);
            [n(1).0, n(3).1, n(3).0]
        }),
        mb_a: c.mb_a(),
        mb_b: c.mb_b(),
        part_left: [0, 1].map(|l| core::array::from_fn(|r| part(l, 0, r).0)),
        part_top: [0, 1].map(|l| core::array::from_fn(|k| part(l, k, 0).1)),
        cur_part: [0, 1].map(|l| {
            core::array::from_fn(|i| match inside(i) {
                (true, (x, y), _) => part(l, x, y).0,
                (false, _, (x, y)) => part(l, x, y).1,
            })
        }),
    }
}

/// The syntax context of `cur` at `ctx` in a slice of kind `slice`.
pub fn syntax(slice: SliceKind, before: &[MbHead], cur: &MbHead, ctx: &MbCtx) -> Derived {
    let (a, b) = mb_a_b(before, ctx);
    let (sa, sb, sc) = (a.map(MbSummary::of), b.map(MbSummary::of), MbSummary::of(cur));
    let (left_modes, top_modes) = modes(before, ctx);
    let part = |d: Option<&MbHead>, bx: usize, by: usize| d.map_or(PartNb::Unavailable, |d| part_of_block(d, bx, by));
    Derived {
        slice,
        inter: !cur.is_intra(),
        left_modes,
        top_modes,
        luma_left: sa.map(|s| core::array::from_fn(|r| s.luma[block_at(3, r)])),
        luma_top: sb.map(|s| core::array::from_fn(|c| s.luma[block_at(c, 3)])),
        chroma_left: core::array::from_fn(|c| sa.map(|s| [s.chroma[c][1], s.chroma[c][3]])),
        chroma_top: core::array::from_fn(|c| sb.map(|s| [s.chroma[c][2], s.chroma[c][3]])),
        cur_luma: core::array::from_fn(|i| sc.luma[block_at(i % 4, i / 4)]),
        cur_chroma: sc.chroma.map(|c| [c[0], c[1], c[2]]),
        mb_a: a.map(nb_mb),
        mb_b: b.map(nb_mb),
        part_left: [
            core::array::from_fn(|r| part(a, 3, r)),
            core::array::from_fn(|r| list1(a, 3, r, slice)),
        ],
        part_top: [
            core::array::from_fn(|c| part(b, c, 3)),
            core::array::from_fn(|c| list1(b, c, 3, slice)),
        ],
        cur_part: [
            core::array::from_fn(|i| part_of_block(cur, i % 4, i / 4)),
            core::array::from_fn(|i| list1(Some(cur), i % 4, i / 4, slice)),
        ],
    }
}
