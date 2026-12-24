//! What the context derivations of 9.3.3.1.1 read from a neighbouring macroblock (as a
//! whole) or from a neighbouring partition (6.4.11.7).

use crate::analysis::decision::{LumaMode, MbDecision};
use crate::entropy::summary::MbSummary;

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
    pub fn of(d: &MbDecision) -> NbMb {
        NbMb::with(d, &MbSummary::of(d))
    }

    /// `of` with the macroblock's summary already derived.
    pub fn with(d: &MbDecision, s: &MbSummary) -> NbMb {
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
    Inter { ref_idx: u8, mvd: [i32; 2] },
}

impl PartNb {
    /// The partition of `d` covering 4x4 block (bx, by) (block units, raster).
    pub fn of_block(d: &MbDecision, bx: usize, by: usize) -> PartNb {
        match &d.luma_mode {
            LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } | LumaMode::I16x16 { .. } => PartNb::Intra,
            LumaMode::PSkip { .. } => PartNb::Skip,
            LumaMode::Inter(p) => {
                let k = p.part.part_of(bx, by);
                PartNb::Inter {
                    ref_idx: p.ref_idx[k],
                    mvd: [i32::from(p.mvd[k].x), i32::from(p.mvd[k].y)],
                }
            }
            LumaMode::BDirect { skip: true, .. } => PartNb::Skip,
            LumaMode::BDirect { skip: false, .. } => PartNb::OtherList,
            LumaMode::BInter(_) => Self::of_block_list(d, 0, bx, by),
        }
    }

    /// The partition of `d` covering 4x4 block (bx, by), as list `list` sees it.
    pub fn of_block_list(d: &MbDecision, list: usize, bx: usize, by: usize) -> PartNb {
        match &d.luma_mode {
            LumaMode::BInter(p) => match p.motion.list(list) {
                m if m.ref_idx >= 0 => PartNb::Inter {
                    ref_idx: m.ref_idx as u8,
                    mvd: [i32::from(p.mvd[list].x), i32::from(p.mvd[list].y)],
                },
                _ => PartNb::OtherList,
            },
            _ if list == 0 => Self::of_block(d, bx, by),
            LumaMode::BDirect { .. } | LumaMode::PSkip { .. } | LumaMode::Inter(_) => Self::of_block(d, bx, by),
            LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } | LumaMode::I16x16 { .. } => PartNb::Intra,
        }
    }
}
