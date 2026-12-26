//! What the analysis decides about one macroblock: type, modes and motion (`LumaMode`), and
//! `MbHead`, everything the macroblock syntax (7.3.5) needs but the level values.

use super::decide::AnalysisParams;
use super::state::LevelMap;
use crate::inter::{BiMotion, Mv, Partition};
use crate::syntax::sps::DIRECT_8X8_INFERENCE;

/// The list-0 prediction of an inter macroblock: per partition (mbPartIdx) the reference
/// index, the vector and the coded vector difference mvd_l0 (vector minus prediction).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterPred {
    pub part: Partition,
    pub ref_idx: [u8; 4],
    pub mv: [Mv; 4],
    pub mvd: [Mv; 4],
}

/// A B_L0_16x16, B_L1_16x16 or B_Bi_16x16 macroblock (Table 7-14): the motion of each
/// list (refIdx -1 for an unused list) and its coded vector difference mvd_lX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BPred {
    pub motion: BiMotion,
    pub mvd: [Mv; 2],
}

impl BPred {
    /// mb_type in a B slice: 1 (L0), 2 (L1) or 3 (Bi).
    pub fn mb_type(&self) -> u8 {
        match (self.motion.l0.ref_idx >= 0, self.motion.l1.ref_idx >= 0) {
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
            (false, false) => panic!("a B_16x16 macroblock predicts from a list"),
        }
    }
}

/// How the luma of a macroblock is predicted (the macroblock type, Tables 7-11 and 7-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LumaMode {
    I16x16 {
        mode: u8,
    },
    I4x4 {
        modes: [u8; 16],
    },
    /// Intra_8x8 (transform_size_8x8_flag 1): Intra8x8PredMode per luma8x8BlkIdx.
    I8x8 {
        modes: [u8; 4],
    },
    /// P_Skip: reference 0, vector `mv` (8.4.1.1), no residual.
    PSkip {
        mv: Mv,
    },
    Inter(InterPred),
    /// B_Skip (`skip`, no residual) or B_Direct_16x16: spatial direct motion per 8x8
    /// quadrant (8.4.1.2.2 with direct_8x8_inference_flag 1).
    BDirect {
        skip: bool,
        motion: [BiMotion; 4],
    },
    BInter(BPred),
}

/// The luma transform of a macroblock that may choose it (transform_size_8x8_flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformSize {
    T4x4,
    T8x8,
}

impl TransformSize {
    /// Whether an inter macroblock of mode `mode` may use the 8x8 transform: only where
    /// macroblock_layer() can say so (7.3.5), so with transform_8x8_mode_flag 1, no partition
    /// under 8x8, and direct motion only with direct_8x8_inference_flag 1; and never under
    /// transform bypass, whose path codes 4x4 blocks.
    pub fn may_be_8x8(mode: &LumaMode, ap: &AnalysisParams) -> bool {
        let shape = match mode {
            LumaMode::Inter(p) => match p.part {
                Partition::P16x16 | Partition::P16x8 | Partition::P8x16 | Partition::P8x8 => true,
            },
            LumaMode::BInter(_) => true,
            LumaMode::BDirect { .. } => DIRECT_8X8_INFERENCE,
            LumaMode::PSkip { .. } | LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => false,
        };
        shape && ap.transform_8x8_mode && !ap.transform_bypass
    }
}

/// Everything the macroblock syntax (7.3.5) needs of a macroblock but its level values:
/// type, modes, motion, QP, and which levels are not zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbHead {
    pub luma_mode: LumaMode,
    pub chroma_mode: u8,
    pub qp: u8,
    pub map: LevelMap,
    /// An inter macroblock whose luma levels are of the 8x8 transform; false without any.
    pub inter_8x8: bool,
}

impl MbHead {
    /// A macroblock without levels.
    pub fn new(luma_mode: LumaMode, chroma_mode: u8, qp: u8) -> MbHead {
        MbHead {
            luma_mode,
            chroma_mode,
            qp,
            map: LevelMap::default(),
            inter_8x8: false,
        }
    }

    pub fn is_i16x16(&self) -> bool {
        matches!(self.luma_mode, LumaMode::I16x16 { .. })
    }

    pub fn is_intra(&self) -> bool {
        matches!(
            self.luma_mode,
            LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. }
        )
    }

    /// P_Skip or B_Skip: nothing but the skip signal is coded.
    pub fn is_skip(&self) -> bool {
        matches!(
            self.luma_mode,
            LumaMode::PSkip { .. } | LumaMode::BDirect { skip: true, .. }
        )
    }

    /// transform_size_8x8_flag.
    pub fn transform_8x8(&self) -> bool {
        matches!(self.luma_mode, LumaMode::I8x8 { .. }) || self.inter_8x8
    }

    /// CodedBlockPatternLuma (`LevelMap::cbp_luma`).
    pub fn cbp_luma(&self) -> u8 {
        self.map.cbp_luma(self.is_i16x16())
    }

    /// CodedBlockPatternChroma (`LevelMap::cbp_chroma`).
    pub fn cbp_chroma(&self) -> u8 {
        self.map.cbp_chroma()
    }

    /// Whether macroblock_layer() codes mb_qp_delta (7.3.5): Intra_16x16 always, otherwise
    /// only with residual. A macroblock without it keeps QPY,PRED (7.4.5).
    pub fn codes_qp_delta(&self) -> bool {
        Self::codes_qp_delta_of(self.is_i16x16(), self.cbp_luma(), self.cbp_chroma())
    }

    /// `codes_qp_delta` from the macroblock type and the coded-block patterns.
    pub fn codes_qp_delta_of(i16x16: bool, cbp_luma: u8, cbp_chroma: u8) -> bool {
        i16x16 || cbp_luma > 0 || cbp_chroma > 0
    }

    /// The QP the macroblock has after one whose QPY is `pred` (the slice QP for a slice's
    /// first): one without mb_qp_delta (P_Skip, or no residual and not Intra_16x16) has
    /// QPY = QPY,PRED (7.4.5). It has no level, so its samples do not depend on the QP;
    /// only deblocking and the next macroblock's QPY,PRED read it.
    pub fn settle(&mut self, pred: u8) {
        if !self.codes_qp_delta() {
            self.qp = pred;
        }
    }
}
