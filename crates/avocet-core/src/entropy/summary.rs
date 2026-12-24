//! What the macroblock syntax and the neighbour contexts read from a decision's levels
//! (TotalCoeff per block, the coded-block patterns, the DC coded flags), derived once per
//! macroblock and carried, so the writer does not count the same levels again for every
//! neighbour that reads them (WP9 round 4). Every value is `MbDecision`'s own derivation.

use crate::analysis::MbCtx;
use crate::analysis::decision::MbDecision;
use crate::analysis::neighbours::{mb_a_b, mode_neighbours};
use crate::entropy::nb::{NbMb, PartNb};
use crate::entropy::writer::{SliceKind, SyntaxCtx};
use crate::intra::modes::block_at;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbSummary {
    /// TotalCoeff by luma4x4BlkIdx (`MbDecision::luma_total_coeff`).
    pub luma: [u8; 16],
    /// TotalCoeff of the chroma AC blocks (`MbDecision::chroma_total_coeff`).
    pub chroma: [[u8; 4]; 2],
    pub cbp_luma: u8,
    pub cbp_chroma: u8,
    /// coded_block_flag of the Intra16x16DCLevel block (false when not Intra_16x16).
    pub luma_dc_coded: bool,
    /// coded_block_flag of the chroma DC blocks (Cb, Cr).
    pub chroma_dc_coded: [bool; 2],
}

impl MbSummary {
    /// A macroblock without a level: every skipped one (7.3.4 codes no residual for it).
    const EMPTY: MbSummary = MbSummary {
        luma: [0; 16],
        chroma: [[0; 4]; 2],
        cbp_luma: 0,
        cbp_chroma: 0,
        luma_dc_coded: false,
        chroma_dc_coded: [false; 2],
    };

    pub fn of(d: &MbDecision) -> MbSummary {
        if d.is_skip() {
            return MbSummary::EMPTY;
        }
        let luma = core::array::from_fn(|blk| d.luma_total_coeff(blk));
        let chroma = core::array::from_fn(|c| core::array::from_fn(|blk| d.chroma_total_coeff(c, blk)));
        let chroma_dc_coded = d.chroma_dc.map(|dc| dc.iter().any(|&v| v != 0));
        MbSummary {
            luma,
            chroma,
            cbp_luma: MbDecision::cbp_luma_of(d.is_i16x16(), &luma),
            cbp_chroma: MbDecision::cbp_chroma_of(&chroma, chroma_dc_coded),
            luma_dc_coded: d.is_i16x16() && d.luma_dc.iter().any(|&v| v != 0),
            chroma_dc_coded,
        }
    }
}

/// The summaries `SyntaxCtx::gather_with` reads: the current macroblock's, and A's and B's
/// when available.
#[derive(Clone, Copy, Debug)]
pub struct Summaries<'s> {
    pub cur: &'s MbSummary,
    pub a: Option<&'s MbSummary>,
    pub b: Option<&'s MbSummary>,
}

impl SyntaxCtx {
    /// `decisions` holds the macroblocks before `ctx.addr` (as for `mb_a_b`); `cur` is the
    /// current one.
    pub fn gather(slice: SliceKind, decisions: &[MbDecision], cur: &MbDecision, ctx: &MbCtx) -> SyntaxCtx {
        let (a, b) = mb_a_b(decisions, ctx);
        let (sc, sa, sb) = (MbSummary::of(cur), a.map(MbSummary::of), b.map(MbSummary::of));
        let sums = Summaries {
            cur: &sc,
            a: sa.as_ref(),
            b: sb.as_ref(),
        };
        Self::gather_with(slice, decisions, cur, ctx, &sums)
    }

    /// `gather` with the summaries of the current macroblock and of A and B already derived
    /// (`sums.a` and `sums.b` present exactly when `mb_a_b` finds A and B).
    pub fn gather_with(
        slice: SliceKind,
        decisions: &[MbDecision],
        cur: &MbDecision,
        ctx: &MbCtx,
        sums: &Summaries,
    ) -> SyntaxCtx {
        let (a, b) = mb_a_b(decisions, ctx);
        assert!(
            a.is_some() == sums.a.is_some() && b.is_some() == sums.b.is_some(),
            "summaries for exactly the available neighbours"
        );
        let (left_modes, top_modes) = mode_neighbours(decisions, ctx);
        let (sa, sb) = (sums.a, sums.b);
        SyntaxCtx {
            slice,
            inter: !cur.is_intra(),
            left_modes,
            top_modes,
            luma_left: sa.map(|s| core::array::from_fn(|r| s.luma[block_at(3, r)])),
            luma_top: sb.map(|s| core::array::from_fn(|c| s.luma[block_at(c, 3)])),
            chroma_left: core::array::from_fn(|c| sa.map(|s| [s.chroma[c][1], s.chroma[c][3]])),
            chroma_top: core::array::from_fn(|c| sb.map(|s| [s.chroma[c][2], s.chroma[c][3]])),
            cur_luma: sums.cur.luma,
            cur_chroma: sums.cur.chroma,
            mb_a: a.zip(sa).map(|(d, s)| NbMb::with(d, s)),
            mb_b: b.zip(sb).map(|(d, s)| NbMb::with(d, s)),
            part_left: core::array::from_fn(|r| a.map_or(PartNb::Unavailable, |d| PartNb::of_block(d, 3, r))),
            part_top: core::array::from_fn(|c| b.map_or(PartNb::Unavailable, |d| PartNb::of_block(d, c, 3))),
            cur_part: core::array::from_fn(|i| PartNb::of_block(cur, i % 4, i / 4)),
            part_left1: core::array::from_fn(|r| list1(a, 3, r, slice)),
            part_top1: core::array::from_fn(|c| list1(b, c, 3, slice)),
            cur_part1: core::array::from_fn(|i| list1(Some(cur), i % 4, i / 4, slice)),
        }
    }
}

/// The list-1 partition of `d` at block (bx, by) in a B slice; `Unavailable` elsewhere.
fn list1(d: Option<&MbDecision>, bx: usize, by: usize, slice: SliceKind) -> PartNb {
    match (d, slice) {
        (Some(d), SliceKind::B { .. }) => PartNb::of_block_list(d, 1, bx, by),
        _ => PartNb::Unavailable,
    }
}
