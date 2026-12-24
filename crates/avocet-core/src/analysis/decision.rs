//! The decision record of one macroblock: everything the macroblock syntax (7.3.5) needs.
//! Coded-block patterns and coefficient counts are derived from the levels, never stored.

use crate::inter::{BiMotion, BlockMotion, Mv, Partition};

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

/// Transform coefficient levels in coding order. `luma` is indexed by luma4x4BlkIdx and
/// holds each block's 16 levels in zig-zag order; for Intra_16x16 entry 0 of each block is
/// zero (the DC travels in `luma_dc`). Chroma AC lists likewise keep entry 0 zero. With the
/// 8x8 transform, `luma[4 * b8 + k][i]` is entry `4 * i + k` of 8x8 block b8's 64 levels: the
/// four interleaved 4x4 lists of 7.3.5.3.1 that CAVLC codes (see `luma8x8`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MbDecision {
    pub luma_mode: LumaMode,
    pub chroma_mode: u8,
    pub qp: u8,
    pub luma_dc: [i32; 16],
    pub luma: [[i32; 16]; 16],
    pub chroma_dc: [[i32; 4]; 2],
    pub chroma_ac: [[[i32; 16]; 4]; 2],
}

impl MbDecision {
    pub fn is_i16x16(&self) -> bool {
        matches!(self.luma_mode, LumaMode::I16x16 { .. })
    }

    pub fn is_intra(&self) -> bool {
        matches!(
            self.luma_mode,
            LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. }
        )
    }

    /// The list-0 motion of 4x4 block (bx, by) (block units, raster).
    pub fn block_motion(&self, bx: usize, by: usize) -> BlockMotion {
        match &self.luma_mode {
            LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => BlockMotion::INTRA,
            LumaMode::PSkip { mv } => BlockMotion { ref_idx: 0, mv: *mv },
            LumaMode::Inter(p) => {
                let k = p.part.part_of(bx, by);
                BlockMotion {
                    ref_idx: p.ref_idx[k] as i8,
                    mv: p.mv[k],
                }
            }
            LumaMode::BDirect { .. } | LumaMode::BInter(_) => self.bi_motion(bx, by).l0,
        }
    }

    /// The motion of 4x4 block (bx, by) in both lists (list 1 unused outside B pictures).
    pub fn bi_motion(&self, bx: usize, by: usize) -> BiMotion {
        match &self.luma_mode {
            LumaMode::BDirect { motion, .. } => motion[2 * (by / 2) + bx / 2],
            LumaMode::BInter(p) => p.motion,
            _ => BiMotion {
                l0: self.block_motion(bx, by),
                l1: BlockMotion::INTRA,
            },
        }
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
        matches!(self.luma_mode, LumaMode::I8x8 { .. })
    }

    /// The 64 levels of 8x8 block `b8` in 8x8 zig-zag order (level8x8 of 7.3.5.3.1).
    pub fn luma8x8(&self, b8: usize) -> [i32; 64] {
        core::array::from_fn(|n| self.luma[4 * b8 + n % 4][n / 4])
    }

    /// TotalCoeff of luma block `blk` (AC only for Intra_16x16; 0 when not coded).
    pub fn luma_total_coeff(&self, blk: usize) -> u8 {
        nonzero(&self.luma[blk])
    }

    /// TotalCoeff of the AC levels of chroma block `blk` (0..4) of component `c` (0 Cb, 1 Cr).
    pub fn chroma_total_coeff(&self, c: usize, blk: usize) -> u8 {
        nonzero(&self.chroma_ac[c][blk])
    }

    /// CodedBlockPatternLuma: bit b8 set when an 8x8 quadrant has a non-zero level. An
    /// Intra_16x16 macroblock codes all AC blocks or none, so its value is 0 or 15.
    pub fn cbp_luma(&self) -> u8 {
        // An OR over the quadrant's 64 levels (no early exit, so it stays in vector lanes).
        let quad = |b8: usize| self.luma[4 * b8..4 * b8 + 4].iter().flatten().fold(0, |a, &v| a | v) != 0;
        let bits = (0..4).filter(|&b8| quad(b8)).fold(0u8, |acc, b8| acc | 1 << b8);
        if self.is_i16x16() && bits != 0 { 15 } else { bits }
    }

    /// `cbp_luma` from the blocks' TotalCoeff (by luma4x4BlkIdx: quadrant b8 is blocks
    /// 4 * b8 .. 4 * b8 + 4).
    pub fn cbp_luma_of(i16x16: bool, luma_counts: &[u8; 16]) -> u8 {
        let quad = |b8: usize| luma_counts[4 * b8..4 * b8 + 4].iter().any(|&n| n > 0);
        let bits = (0..4).filter(|&b8| quad(b8)).fold(0u8, |acc, b8| acc | 1 << b8);
        if i16x16 && bits != 0 { 15 } else { bits }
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

    /// CodedBlockPatternChroma: 2 with AC levels, 1 with DC levels only, else 0.
    pub fn cbp_chroma(&self) -> u8 {
        let counts = core::array::from_fn(|c| core::array::from_fn(|blk| self.chroma_total_coeff(c, blk)));
        Self::cbp_chroma_of(&counts, self.chroma_dc.map(|dc| dc.iter().any(|&v| v != 0)))
    }

    /// `cbp_chroma` from the AC blocks' TotalCoeff and whether each DC block has a level.
    pub fn cbp_chroma_of(ac_counts: &[[u8; 4]; 2], dc_coded: [bool; 2]) -> u8 {
        let ac = ac_counts.iter().flatten().any(|&n| n > 0);
        if ac { 2 } else { u8::from(dc_coded[0] || dc_coded[1]) }
    }
}

/// The number of non-zero levels of a block (a lane-wise compare and sum).
fn nonzero(levels: &[i32; 16]) -> u8 {
    levels.iter().map(|&v| u8::from(v != 0)).sum()
}

/// Constructed samples of one macroblock, prior to deblocking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MbPixels {
    pub y: [u8; 256],
    pub cb: [u8; 64],
    pub cr: [u8; 64],
}

/// Source samples of one macroblock.
pub type SourceMb = MbPixels;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MbOutcome {
    pub decision: MbDecision,
    pub recon: MbPixels,
}
