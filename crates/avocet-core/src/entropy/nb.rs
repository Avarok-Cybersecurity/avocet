//! What the context derivations of 9.3.3.1.1 read from a neighbouring macroblock (as a
//! whole) or from a neighbouring partition (6.4.11.7).

use crate::analysis::decision::{LumaMode, MbDecision};
use crate::analysis::window::{CtxEntry, EntryKind, abs_mvd, flag};

/// The prediction class of a neighbouring macroblock, as the ctxIdxInc rules of 9.3.3.1.1
/// distinguish them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NbKind {
    I4x4,
    I16x16,
    /// P_Skip or B_Skip.
    Skip,
    /// B_Direct_16x16.
    Direct,
    /// P_L0_16x16, P_L0_L0_16x8, P_L0_L0_8x16, P_8x8 or a B_16x16 type.
    Inter,
}

impl NbKind {
    pub fn is_intra(self) -> bool {
        matches!(self, NbKind::I4x4 | NbKind::I16x16)
    }
}

/// What CABAC's context derivations (9.3.3.1.1) read from macroblock A or B as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NbMb {
    pub kind: NbKind,
    pub cbp_luma: u8,
    pub cbp_chroma: u8,
    pub chroma_pred_mode: u8,
    /// coded_block_flag of the Intra16x16DCLevel block (false when not Intra_16x16).
    pub luma_dc_coded: bool,
    /// coded_block_flag of the chroma DC blocks (Cb, Cr).
    pub chroma_dc_coded: [bool; 2],
    /// transform_size_8x8_flag.
    pub transform_8x8: bool,
}

impl NbMb {
    /// Macroblock A or B from its context entry; `None` when it is not available.
    pub fn of_entry(e: &CtxEntry) -> Option<NbMb> {
        let kind = match e.kind {
            EntryKind::Unavailable => return None,
            EntryKind::I4x4 | EntryKind::I8x8 => NbKind::I4x4,
            EntryKind::I16x16 => NbKind::I16x16,
            EntryKind::PSkip | EntryKind::BSkip => NbKind::Skip,
            EntryKind::BDirect => NbKind::Direct,
            EntryKind::P16x16
            | EntryKind::P16x8
            | EntryKind::P8x16
            | EntryKind::P8x8
            | EntryKind::BL0
            | EntryKind::BL1
            | EntryKind::BBi => NbKind::Inter,
        };
        let has = |f: u8| e.flags & f != 0;
        Some(NbMb {
            kind,
            cbp_luma: e.cbp & 15,
            cbp_chroma: e.cbp >> 4,
            chroma_pred_mode: e.chroma_mode,
            luma_dc_coded: has(flag::LUMA_DC),
            chroma_dc_coded: [has(flag::CB_DC), has(flag::CR_DC)],
            transform_8x8: has(flag::TRANSFORM_8X8),
        })
    }
}

/// What the partition A or B next to the current one contributes to the ref_idx_lX and
/// mvd_lX contexts of one list (9.3.3.1.1.6, 9.3.3.1.1.7). In P slices every inter
/// partition predicts from list 0; in B slices `OtherList` is an inter partition whose
/// predModeEqualFlagN is 0 for the list (it does not predict from it, or it is
/// B_Direct_16x16): like a skipped one, it adds 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartNb {
    Unavailable,
    Skip,
    Intra,
    OtherList,
    /// `mvd`: absMvdComp per component, clamped to 255 (`abs_mvd`).
    Inter {
        ref_idx: u8,
        mvd: [u8; 2],
    },
}

impl PartNb {
    /// Quadrant `q` of a neighbour's context entry as list `list` sees it.
    pub fn of_entry(e: &CtxEntry, list: usize, q: usize) -> PartNb {
        match e.kind {
            EntryKind::Unavailable => PartNb::Unavailable,
            EntryKind::PSkip | EntryKind::BSkip => PartNb::Skip,
            EntryKind::I4x4 | EntryKind::I8x8 | EntryKind::I16x16 => PartNb::Intra,
            EntryKind::BDirect => PartNb::OtherList,
            EntryKind::P16x16
            | EntryKind::P16x8
            | EntryKind::P8x16
            | EntryKind::P8x8
            | EntryKind::BL0
            | EntryKind::BL1
            | EntryKind::BBi => match e.ref_idx[list][q] {
                r if r >= 0 => PartNb::Inter {
                    ref_idx: r as u8,
                    mvd: e.mvd[list][q],
                },
                _ => PartNb::OtherList,
            },
        }
    }

    /// The partitions of `d`'s 4x4 blocks (raster, 4 * by + bx) as list `list` sees them.
    /// Outside B slices every inter partition predicts from list 0, whichever `list`.
    pub fn of_mb(d: &MbDecision, list: usize) -> [PartNb; 16] {
        match &d.luma_mode {
            LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } | LumaMode::I16x16 { .. } => [PartNb::Intra; 16],
            LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. } => [PartNb::Skip; 16],
            LumaMode::BDirect { skip: false, .. } => [PartNb::OtherList; 16],
            LumaMode::Inter(p) => {
                let parts: [PartNb; 4] = core::array::from_fn(|k| PartNb::Inter {
                    ref_idx: p.ref_idx[k],
                    mvd: abs_mvd(p.mvd[k]),
                });
                core::array::from_fn(|i| parts[p.part.part_of(i % 4, i / 4)])
            }
            LumaMode::BInter(p) => {
                let ref_idx = p.motion.list(list).ref_idx;
                let part = if ref_idx >= 0 {
                    PartNb::Inter {
                        ref_idx: ref_idx as u8,
                        mvd: abs_mvd(p.mvd[list]),
                    }
                } else {
                    PartNb::OtherList
                };
                [part; 16]
            }
        }
    }
}
