//! What the macroblock syntax and the neighbour contexts read from a decision's levels
//! (TotalCoeff per block, the coded-block patterns, the DC coded flags), derived once per
//! macroblock and carried, so the writer does not count the same levels again for every
//! neighbour that reads them (WP9 round 4). Every value is `MbDecision`'s own derivation.

use crate::analysis::decision::MbDecision;
use crate::analysis::window::{CtxEntry, Window};
use crate::entropy::nb::{NbMb, PartNb};
use crate::entropy::writer::{SliceKind, SyntaxCtx};
use crate::intra::modes::ModeNb;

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

impl SyntaxCtx {
    /// The context of `cur` (summary `sum`) in a slice of kind `slice`, its neighbours read
    /// from `win`: the slice coder's window, whose entries carry the residual fields.
    pub fn from_window(slice: SliceKind, win: &Window, cur: &MbDecision, sum: &MbSummary) -> SyntaxCtx {
        let (a, b) = (win.a, win.b);
        let (av, bv) = (a.available(), b.available());
        let b_slice = matches!(slice, SliceKind::B { .. });
        let list1 = |e: &CtxEntry, q: usize| {
            if b_slice {
                PartNb::of_entry(e, 1, q)
            } else {
                PartNb::Unavailable
            }
        };
        SyntaxCtx {
            slice,
            inter: !cur.is_intra(),
            left_modes: a.modes.map(ModeNb),
            top_modes: b.modes.map(ModeNb),
            luma_left: av.then_some(a.luma),
            luma_top: bv.then_some(b.luma),
            chroma_left: a.chroma.map(|c| av.then_some(c)),
            chroma_top: b.chroma.map(|c| bv.then_some(c)),
            cur_luma: sum.luma,
            cur_chroma: sum.chroma,
            mb_a: NbMb::of_entry(a),
            mb_b: NbMb::of_entry(b),
            part_left: core::array::from_fn(|r| PartNb::of_entry(a, 0, r / 2)),
            part_top: core::array::from_fn(|c| PartNb::of_entry(b, 0, c / 2)),
            cur_part: PartNb::of_mb(cur, 0),
            part_left1: core::array::from_fn(|r| list1(a, r / 2)),
            part_top1: core::array::from_fn(|c| list1(b, c / 2)),
            cur_part1: if b_slice {
                PartNb::of_mb(cur, 1)
            } else {
                [PartNb::Unavailable; 16]
            },
        }
    }
}
