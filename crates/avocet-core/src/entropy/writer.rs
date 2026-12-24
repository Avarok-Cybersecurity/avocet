//! The entropy-coder seam: the syntax elements of I, P and B macroblocks, and the neighbour
//! values both coders derive their contexts from (CAVLC nC, 9.2.1; CABAC ctxIdxInc, 9.3.3.1.1).

use crate::entropy::nb::{NbMb, PartNb};
use crate::inter::{Mv, Partition};
use crate::intra::modes::{ModeNb, block_at, block_origin};
use alloc::vec::Vec;

/// The slice a macroblock is coded in, as far as the macroblock syntax depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceKind {
    I,
    /// A P slice with num_ref_idx_l0_active_minus1 + 1 = `num_ref_idx_active`.
    P {
        num_ref_idx_active: u8,
    },
    /// A B slice with `l0` and `l1` active references in the two lists.
    B {
        l0: u8,
        l1: u8,
    },
}

impl SliceKind {
    /// The active references of list `list` (0 or 1).
    pub fn active_refs(self, list: u8) -> u8 {
        match (self, list) {
            (SliceKind::P { num_ref_idx_active }, 0) => num_ref_idx_active,
            (SliceKind::B { l0, .. }, 0) => l0,
            (SliceKind::B { l1, .. }, 1) => l1,
            _ => panic!("{self:?} has no list {list}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MbType {
    /// I_NxN (Intra_4x4, or Intra_8x8 when transform_size_8x8_flag follows as 1).
    I4x4,
    /// I_16x16_<pred_mode>_<cbp_chroma>_<cbp_luma> (Table 7-11).
    I16x16 {
        pred_mode: u8,
        cbp_luma: u8,
        cbp_chroma: u8,
    },
    /// P_L0_16x16, P_L0_L0_16x8, P_L0_L0_8x16 or P_8x8 (Table 7-13).
    P(Partition),
    /// An inter mb_type of a B slice by its value 0..=22 (Table 7-14): 0 B_Direct_16x16,
    /// 1 B_L0_16x16, 2 B_L1_16x16, 3 B_Bi_16x16.
    B(u8),
}

impl MbType {
    /// The value of mb_type in an I slice (Table 7-11).
    pub fn i_slice_value(self) -> u8 {
        match self {
            MbType::I4x4 => 0,
            MbType::I16x16 {
                pred_mode,
                cbp_luma,
                cbp_chroma,
            } => 1 + pred_mode + 4 * cbp_chroma + if cbp_luma == 15 { 12 } else { 0 },
            MbType::P(_) | MbType::B(_) => panic!("inter macroblock types have no I-slice value"),
        }
    }

    /// The value of mb_type in a P slice (Table 7-13; intra types follow at 5, Table 7-11).
    pub fn p_slice_value(self) -> u8 {
        match self {
            MbType::P(Partition::P16x16) => 0,
            MbType::P(Partition::P16x8) => 1,
            MbType::P(Partition::P8x16) => 2,
            MbType::P(Partition::P8x8) => 3,
            MbType::B(_) => panic!("B macroblock types have no P-slice value"),
            intra => 5 + intra.i_slice_value(),
        }
    }

    /// The value of mb_type in a B slice (Table 7-14; intra types follow at 23, Table 7-11).
    pub fn b_slice_value(self) -> u8 {
        match self {
            MbType::B(v) => v,
            MbType::P(_) => panic!("P macroblock types have no B-slice value"),
            intra => 23 + intra.i_slice_value(),
        }
    }
}

/// The mode syntax of an I macroblock: per 4x4 (or 8x8) block `None` for
/// prev_intra4x4_pred_mode_flag (prev_intra8x8_pred_mode_flag) = 1 or `Some(rem_...)`; then
/// intra_chroma_pred_mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntraPredSyntax {
    pub luma4x4: Option<[Option<u8>; 16]>,
    pub luma8x8: Option<[Option<u8>; 4]>,
    pub chroma: u8,
}

/// Which residual block a coefficient list is (7.3.5.3), with its maxNumCoeff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockCat {
    LumaDc,
    LumaAc,
    Luma4x4,
    ChromaDc {
        comp: u8,
    },
    ChromaAc {
        comp: u8,
    },
    /// The 64 levels of an 8x8 luma block (level8x8, 7.3.5.3.1), `blk` its luma8x8BlkIdx.
    Luma8x8,
}

impl BlockCat {
    pub fn max_num_coeff(self) -> usize {
        match self {
            BlockCat::LumaDc | BlockCat::Luma4x4 => 16,
            BlockCat::LumaAc | BlockCat::ChromaAc { .. } => 15,
            BlockCat::ChromaDc { .. } => 4,
            BlockCat::Luma8x8 => 64,
        }
    }
}

/// Neighbour syntax values of the current macroblock. Counts are TotalCoeff(coeff_token):
/// `None` when the neighbouring macroblock is not available.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxCtx {
    pub slice: SliceKind,
    /// Whether the current macroblock is inter predicted (selects the me(v) column of
    /// coded_block_pattern, Table 9-4).
    pub inter: bool,
    pub left_modes: [ModeNb; 4],
    pub top_modes: [ModeNb; 4],
    /// Luma blocks left of block column 0 (by row) and above block row 0 (by column).
    pub luma_left: Option<[u8; 4]>,
    pub luma_top: Option<[u8; 4]>,
    /// Per component: chroma blocks left (by row) and above (by column).
    pub chroma_left: [Option<[u8; 2]>; 2],
    pub chroma_top: [Option<[u8; 2]>; 2],
    /// The current macroblock's own counts, by luma4x4BlkIdx and chroma4x4BlkIdx.
    pub cur_luma: [u8; 16],
    pub cur_chroma: [[u8; 4]; 2],
    /// Macroblocks A and B, when available.
    pub mb_a: Option<NbMb>,
    pub mb_b: Option<NbMb>,
    /// Partitions (6.4.11.7) of the 4x4 blocks left of block column 0 (by row) and above
    /// block row 0 (by column), and of the current macroblock's blocks (raster, 4 * by + bx).
    pub part_left: [PartNb; 4],
    pub part_top: [PartNb; 4],
    pub cur_part: [PartNb; 16],
    /// The same for list 1 (B slices; `Unavailable` elsewhere).
    pub part_left1: [PartNb; 4],
    pub part_top1: [PartNb; 4],
    pub cur_part1: [PartNb; 16],
}

impl SyntaxCtx {
    /// The partitions A and B of the partition whose top-left 4x4 block is (bx, by)
    /// (6.4.11.7): inside the current macroblock or in macroblock A or B. Inside, they are
    /// always partitions coded earlier.
    pub fn part_neighbours(&self, bx: usize, by: usize) -> (PartNb, PartNb) {
        self.part_neighbours_list(0, bx, by)
    }

    /// `part_neighbours` as list `list` (0 or 1) sees them.
    pub fn part_neighbours_list(&self, list: u8, bx: usize, by: usize) -> (PartNb, PartNb) {
        let (left, top, cur) = if list == 0 {
            (&self.part_left, &self.part_top, &self.cur_part)
        } else {
            (&self.part_left1, &self.part_top1, &self.cur_part1)
        };
        let a = if bx > 0 { cur[4 * by + bx - 1] } else { left[by] };
        let b = if by > 0 { cur[4 * (by - 1) + bx] } else { top[bx] };
        (a, b)
    }

    /// The counts of the luma blocks A and B of block `blk` (6.4.11.4): inside the current
    /// macroblock or in macroblock A or B; `None` when that macroblock is not available.
    pub fn luma_neighbours(&self, blk: usize) -> (Option<u8>, Option<u8>) {
        let (xo, yo) = block_origin(blk);
        let (bx, by) = (xo / 4, yo / 4);
        let a = if bx > 0 {
            Some(self.cur_luma[block_at(bx - 1, by)])
        } else {
            self.luma_left.map(|l| l[by])
        };
        let b = if by > 0 {
            Some(self.cur_luma[block_at(bx, by - 1)])
        } else {
            self.luma_top.map(|t| t[bx])
        };
        (a, b)
    }

    /// The counts of the chroma blocks A and B of block `blk` (raster in the 8x8 block) of
    /// component `comp` (6.4.11.5).
    pub fn chroma_neighbours(&self, comp: usize, blk: usize) -> (Option<u8>, Option<u8>) {
        let (bx, by) = (blk % 2, blk / 2);
        let cur = &self.cur_chroma[comp];
        let a = if bx > 0 {
            Some(cur[blk - 1])
        } else {
            self.chroma_left[comp].map(|l| l[by])
        };
        let b = if by > 0 {
            Some(cur[blk - 2])
        } else {
            self.chroma_top[comp].map(|t| t[bx])
        };
        (a, b)
    }
}

/// One macroblock's syntax elements, in the order `mb_layer::write` emits them.
pub trait EntropyWriter {
    /// Called once per macroblock of a P or B slice before anything else: whether it is
    /// P_Skip or B_Skip (mb_skip_run in CAVLC, mb_skip_flag in CABAC).
    fn skip(&mut self, ctx: &SyntaxCtx, skipped: bool);
    fn mb_type(&mut self, ctx: &SyntaxCtx, t: MbType);
    /// sub_mb_type of 8x8 partition `part` (0 = P_L0_8x8, Table 7-17).
    fn sub_mb_type(&mut self, ctx: &SyntaxCtx, part: u8, t: u8);
    /// ref_idx_l0 or ref_idx_l1 (`list`) of partition `part`; only called with more than
    /// one active reference in that list.
    fn ref_idx(&mut self, ctx: &SyntaxCtx, list: u8, part: u8, idx: u8);
    /// mvd_l0 or mvd_l1 (`list`) of partition `part`.
    fn mvd(&mut self, ctx: &SyntaxCtx, list: u8, part: u8, mvd: Mv);
    /// transform_size_8x8_flag, present when the PPS has transform_8x8_mode_flag: for
    /// I_NxN, and for an inter macroblock with luma residual (7.3.5).
    fn transform_8x8_flag(&mut self, ctx: &SyntaxCtx, on: bool);
    fn intra_pred(&mut self, ctx: &SyntaxCtx, modes: &IntraPredSyntax);
    fn cbp(&mut self, ctx: &SyntaxCtx, luma: u8, chroma: u8);
    fn qp_delta(&mut self, ctx: &SyntaxCtx, delta: i8);
    /// `coeffs` has `cat.max_num_coeff()` levels in coding order. An 8x8 block comes as one
    /// `BlockCat::Luma8x8` of 64 levels, which CAVLC codes as its four interleaved lists.
    fn residual(&mut self, ctx: &SyntaxCtx, cat: BlockCat, blk: u8, coeffs: &[i32]);
    fn end_mb(&mut self, last_in_slice: bool);
    /// The slice RBSP: slice header and data, with trailing bits.
    fn finish(self) -> Vec<u8>;
}
