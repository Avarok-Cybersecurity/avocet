//! Neighbour data passed into analysis (seam 2 of chapter 2.2): the constructed samples
//! around the macroblock and the Intra4x4PredMode of the adjacent blocks. The sequential
//! driver fills it from the picture and the decisions so far.

use super::ctx::MbCtx;
use super::decision::{LumaMode, MbDecision};
use crate::frame::{Picture, Plane};
use crate::inter::BlockMotion;
use crate::inter::mvpred::MotionNb;
use crate::intra::modes::{ModeNb, block_at};

#[derive(Clone, Debug)]
pub struct Neighbours {
    pub ctx: MbCtx,
    /// p[x, -1] for x = 0..23; 16..23 come from macroblock C and are valid when it is available.
    pub top: [u8; 24],
    pub left: [u8; 16],
    pub corner: u8,
    /// Chroma edges per component (0 Cb, 1 Cr).
    pub top_c: [[u8; 8]; 2],
    pub left_c: [[u8; 8]; 2],
    pub corner_c: [u8; 2],
    /// Modes of the blocks left of column 0 (by row) and above row 0 (by column).
    pub left_modes: [ModeNb; 4],
    pub top_modes: [ModeNb; 4],
}

fn edge<const N: usize>(p: &Plane, x0: usize, y: usize) -> [u8; N] {
    core::array::from_fn(|i| p.at(x0 + i, y))
}

fn column<const N: usize>(p: &Plane, x: usize, y0: usize) -> [u8; N] {
    core::array::from_fn(|i| p.at(x, y0 + i))
}

impl Neighbours {
    /// `decisions` holds the macroblocks before `ctx.addr` in decoding order (see `mb_a_b`).
    pub fn gather(pic: &Picture, decisions: &[MbDecision], ctx: &MbCtx) -> Neighbours {
        let (x, y, av) = (16 * ctx.mb_x, 16 * ctx.mb_y, ctx.avail);
        let (cx, cy) = (x / 2, y / 2);
        let mut top = [0u8; 24];
        if av.b {
            top[..16].copy_from_slice(&edge::<16>(&pic.y, x, y - 1));
        }
        if av.c {
            top[16..].copy_from_slice(&edge::<8>(&pic.y, x + 16, y - 1));
        }
        let chroma = [&pic.cb, &pic.cr];
        let (left_modes, top_modes) = mode_neighbours(decisions, ctx);
        Neighbours {
            ctx: *ctx,
            top,
            left: if av.a { column(&pic.y, x - 1, y) } else { [0; 16] },
            corner: if av.d { pic.y.at(x - 1, y - 1) } else { 0 },
            top_c: chroma.map(|p| if av.b { edge(p, cx, cy - 1) } else { [0; 8] }),
            left_c: chroma.map(|p| if av.a { column(p, cx - 1, cy) } else { [0; 8] }),
            corner_c: chroma.map(|p| if av.d { p.at(cx - 1, cy - 1) } else { 0 }),
            left_modes,
            top_modes,
        }
    }
}

/// The macroblocks A and B of `ctx`, when available. `decisions` holds the macroblocks
/// before `ctx.addr` in decoding order, ending just before it and starting anywhere up to
/// the slice's first macroblock: the whole picture's so far, or only the current slice's (as
/// a slice coded on its own thread has them). Available neighbours are in the slice.
pub fn mb_a_b<'d>(decisions: &'d [MbDecision], ctx: &MbCtx) -> (Option<&'d MbDecision>, Option<&'d MbDecision>) {
    let n = decisions.len();
    let a = ctx.avail.a.then(|| &decisions[n - 1]);
    let b = ctx.avail.b.then(|| &decisions[n - ctx.mb_width]);
    (a, b)
}

/// The ModeNb of the four blocks left of the macroblock and of the four above it.
pub fn mode_neighbours(decisions: &[MbDecision], ctx: &MbCtx) -> ([ModeNb; 4], [ModeNb; 4]) {
    let (a, b) = mb_a_b(decisions, ctx);
    let nb = |d: Option<&MbDecision>, blk: usize| match d {
        None => ModeNb::Unavailable,
        Some(d) => match d.luma_mode {
            LumaMode::I4x4 { modes } => ModeNb::Mode(modes[blk]),
            LumaMode::I8x8 { modes } => ModeNb::Mode(modes[blk / 4]),
            LumaMode::I16x16 { .. }
            | LumaMode::PSkip { .. }
            | LumaMode::Inter(_)
            | LumaMode::BDirect { .. }
            | LumaMode::BInter(_) => ModeNb::NotIntra4x4,
        },
    };
    (
        core::array::from_fn(|r| nb(a, block_at(3, r))),
        core::array::from_fn(|c| nb(b, block_at(c, 3))),
    )
}

impl MotionNb {
    /// The motion around `ctx` from the decisions before it (6.4.11.7 for frame macroblocks:
    /// A's column 3, B's row 3, C's block (0, 3) and D's block (3, 3)); `decisions` as for
    /// `mb_a_b`.
    pub fn gather(decisions: &[MbDecision], ctx: &MbCtx) -> MotionNb {
        Self::gather_with(decisions, ctx, MbDecision::block_motion)
    }

    /// `gather` for list `list` of a B picture.
    pub fn gather_list(decisions: &[MbDecision], ctx: &MbCtx, list: usize) -> MotionNb {
        Self::gather_with(decisions, ctx, |d, bx, by| d.bi_motion(bx, by).list(list))
    }

    fn gather_with(
        decisions: &[MbDecision],
        ctx: &MbCtx,
        motion: impl Fn(&MbDecision, usize, usize) -> BlockMotion,
    ) -> MotionNb {
        let (a, b) = mb_a_b(decisions, ctx);
        let (w, n) = (ctx.mb_width, decisions.len());
        let c = ctx.avail.c.then(|| &decisions[n - w + 1]);
        let d = ctx.avail.d.then(|| &decisions[n - w - 1]);
        MotionNb {
            left: core::array::from_fn(|r| a.map(|m| motion(m, 3, r))),
            top: core::array::from_fn(|k| b.map(|m| motion(m, k, 3))),
            top_right: c.map(|m| motion(m, 0, 3)),
            top_left: d.map(|m| motion(m, 3, 3)),
        }
    }
}
