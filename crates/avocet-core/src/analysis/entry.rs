//! A macroblock's context entries (window.rs) from its head, and the residual
//! fields from its summary once the slice coder has derived it.

use super::decision::{LumaMode, MbHead};
use super::window::{CtxEntry, EntryKind, MbEntries, REF_UNUSED, abs_mvd, flag};
use crate::entropy::summary::MbSummary;
use crate::inter::{BiMotion, Mv, Partition};
use crate::intra::modes::block_at;
use crate::intra::pred4x4::DC;

/// The 4x4 blocks holding the bottom row's two quadrants and the right column's.
const BOTTOM: [(usize, usize); 2] = [(0, 3), (2, 3)];
const RIGHT: [(usize, usize); 2] = [(3, 0), (3, 2)];

/// An entry with `d`'s chroma mode and transform size and no motion, mode DC and residual
/// fields zero.
fn base(d: &MbHead, kind: EntryKind, flags: u8) -> CtxEntry {
    let t8 = if d.transform_8x8() { flag::TRANSFORM_8X8 } else { 0 };
    CtxEntry {
        kind,
        flags: flags | t8,
        cbp: 0,
        chroma_mode: d.chroma_mode,
        luma: [0; 4],
        chroma: [[0; 2]; 2],
        modes: [DC as i8; 4],
        ref_idx: [[REF_UNUSED; 2]; 2],
        mv: [[Mv::ZERO; 2]; 2],
        mvd: [[[0; 2]; 2]; 2],
        reserved: [0; 4],
    }
}

/// Both entries alike: motion uniform over the macroblock, or no motion and no modes.
fn same(e: CtxEntry) -> MbEntries {
    MbEntries { bottom: e, right: e }
}

/// Quadrant `q` of `e`: `m` in both lists.
fn put(e: &mut CtxEntry, q: usize, m: BiMotion) {
    (e.ref_idx[0][q], e.mv[0][q]) = (m.l0.ref_idx, m.l0.mv);
    (e.ref_idx[1][q], e.mv[1][q]) = (m.l1.ref_idx, m.l1.mv);
}

impl MbEntries {
    /// The prediction fields of `d`'s entries; the residual fields are zero.
    pub fn of(d: &MbHead) -> MbEntries {
        match &d.luma_mode {
            LumaMode::I16x16 { .. } => same(base(d, EntryKind::I16x16, flag::INTRA)),
            LumaMode::I4x4 { modes } => {
                let mut bottom = base(d, EntryKind::I4x4, flag::INTRA);
                let mut right = bottom;
                bottom.modes = core::array::from_fn(|c| modes[block_at(c, 3)] as i8);
                right.modes = core::array::from_fn(|r| modes[block_at(3, r)] as i8);
                MbEntries { bottom, right }
            }
            LumaMode::I8x8 { modes } => {
                let mut bottom = base(d, EntryKind::I8x8, flag::INTRA);
                let mut right = bottom;
                bottom.modes = [2, 2, 3, 3].map(|b8| modes[b8] as i8);
                right.modes = [1, 1, 3, 3].map(|b8| modes[b8] as i8);
                MbEntries { bottom, right }
            }
            LumaMode::PSkip { mv } => {
                let mut e = base(d, EntryKind::PSkip, flag::SKIP);
                (e.ref_idx[0], e.mv[0]) = ([0; 2], [*mv; 2]);
                same(e)
            }
            LumaMode::Inter(p) => {
                let kind = match p.part {
                    Partition::P16x16 => EntryKind::P16x16,
                    Partition::P16x8 => EntryKind::P16x8,
                    Partition::P8x16 => EntryKind::P8x16,
                    Partition::P8x8 => EntryKind::P8x8,
                };
                let mut bottom = base(d, kind, 0);
                let mut right = bottom;
                for (e, blocks) in [(&mut bottom, BOTTOM), (&mut right, RIGHT)] {
                    for (q, (bx, by)) in blocks.into_iter().enumerate() {
                        let k = p.part.part_of(bx, by);
                        (e.ref_idx[0][q], e.mv[0][q]) = (p.ref_idx[k] as i8, p.mv[k]);
                        e.mvd[0][q] = abs_mvd(p.mvd[k]);
                    }
                }
                MbEntries { bottom, right }
            }
            LumaMode::BDirect { skip, motion } => {
                let (kind, flags) = if *skip {
                    (EntryKind::BSkip, flag::SKIP)
                } else {
                    (EntryKind::BDirect, 0)
                };
                let mut bottom = base(d, kind, flags);
                let mut right = bottom;
                for q in 0..2 {
                    put(&mut bottom, q, motion[2 + q]);
                    put(&mut right, q, motion[1 + 2 * q]);
                }
                MbEntries { bottom, right }
            }
            LumaMode::BInter(p) => {
                let kind = match p.mb_type() {
                    1 => EntryKind::BL0,
                    2 => EntryKind::BL1,
                    _ => EntryKind::BBi,
                };
                let mut e = base(d, kind, 0);
                let mvd = p.mvd.map(abs_mvd);
                for q in 0..2 {
                    put(&mut e, q, p.motion);
                    (e.mvd[0][q], e.mvd[1][q]) = (mvd[0], mvd[1]);
                }
                same(e)
            }
        }
    }

    /// Fills the residual fields from the macroblock's summary (`i16x16`: whether it is
    /// Intra_16x16, which codes mb_qp_delta without residual).
    pub fn coded(&mut self, s: &MbSummary, i16x16: bool) {
        let mut flags = 0;
        if MbHead::codes_qp_delta_of(i16x16, s.cbp_luma, s.cbp_chroma) {
            flags |= flag::QP_DELTA;
        }
        if s.chroma_dc_coded[0] {
            flags |= flag::CB_DC;
        }
        if s.chroma_dc_coded[1] {
            flags |= flag::CR_DC;
        }
        if s.luma_dc_coded {
            flags |= flag::LUMA_DC;
        }
        let cbp = s.cbp_luma | s.cbp_chroma << 4;
        for e in [&mut self.bottom, &mut self.right] {
            e.flags |= flags;
            e.cbp = cbp;
        }
        self.bottom.luma = core::array::from_fn(|c| s.luma[block_at(c, 3)]);
        self.right.luma = core::array::from_fn(|r| s.luma[block_at(3, r)]);
        self.bottom.chroma = core::array::from_fn(|c| [s.chroma[c][2], s.chroma[c][3]]);
        self.right.chroma = core::array::from_fn(|c| [s.chroma[c][1], s.chroma[c][3]]);
    }
}
