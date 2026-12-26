//! Intra4x4PredMode prediction (8.3.1.1) and the mode syntax it implies
//! (prev_intra4x4_pred_mode_flag / rem_intra4x4_pred_mode, 7.4.5.1).

use super::pred4x4::DC;

/// What the neighbouring 4x4 block A or B contributes to the mode prediction, as the
/// context entry carries it (design 23.2): the block's Intra4x4PredMode or
/// Intra8x8PredMode, DC for an available block not coded in Intra_4x4 or Intra_8x8 (which
/// 8.3.1.1 counts as DC), and a negative value when mbAddrN is not available.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeNb(pub i8);

impl ModeNb {
    /// mbAddrN is not available: the prediction is DC (dcPredModePredictedFlag = 1).
    pub const UNAVAILABLE: ModeNb = ModeNb(-1);
    /// mbAddrN is available but not Intra_4x4 or Intra_8x8: it counts as DC.
    pub const NOT_INTRA4X4: ModeNb = ModeNb(DC as i8);

    /// The block's Intra4x4PredMode.
    pub const fn mode(m: u8) -> ModeNb {
        ModeNb(m as i8)
    }
}

/// predIntra4x4PredMode for neighbours A (left) and B (above): the smaller mode, DC when
/// either is unavailable (negative).
pub fn predicted_mode(a: ModeNb, b: ModeNb) -> u8 {
    let m = a.0.min(b.0);
    if m < 0 { DC } else { m as u8 }
}

/// The coded form of one block's mode: `None` for prev_intra4x4_pred_mode_flag = 1,
/// otherwise `Some(rem_intra4x4_pred_mode)`. Inverse of Equation 8-41.
pub fn mode_syntax(mode: u8, predicted: u8) -> Option<u8> {
    match mode.cmp(&predicted) {
        core::cmp::Ordering::Equal => None,
        core::cmp::Ordering::Less => Some(mode),
        core::cmp::Ordering::Greater => Some(mode - 1),
    }
}

/// Inverse 4x4 luma block scan (6.4.3): position of luma4x4BlkIdx inside the macroblock.
pub const fn block_origin(blk: usize) -> (usize, usize) {
    (8 * ((blk / 4) % 2) + 4 * (blk % 2), 8 * (blk / 8) + 4 * ((blk % 4) / 2))
}

/// luma4x4BlkIdx of the 4x4 block at column `bx`, row `by` (0..4) of a macroblock.
pub const fn block_at(bx: usize, by: usize) -> usize {
    8 * (by / 2) + 4 * (bx / 2) + 2 * (by % 2) + (bx % 2)
}

/// Neighbours A and B of 4x4 block `blk` (6.4.11.4): inside the macroblock they are blocks
/// already given a mode in `modes`; on its left or top edge they come from the adjacent
/// macroblocks, described by `left` (by block row) and `top` (by block column).
pub fn block_neighbour_modes(blk: usize, modes: &[u8; 16], left: &[ModeNb; 4], top: &[ModeNb; 4]) -> (ModeNb, ModeNb) {
    let (xo, yo) = block_origin(blk);
    let (bx, by) = (xo / 4, yo / 4);
    let a = if bx > 0 {
        ModeNb::mode(modes[block_at(bx - 1, by)])
    } else {
        left[by]
    };
    let b = if by > 0 {
        ModeNb::mode(modes[block_at(bx, by - 1)])
    } else {
        top[bx]
    };
    (a, b)
}

/// Neighbours A and B of 8x8 block `b8` (6.4.11.2, 8.3.2.1): inside the macroblock they are
/// 8x8 blocks already given a mode in `modes`; on its edges they come from `left` (by 4x4
/// block row) and `top` (by 4x4 block column). For an Intra_4x4 neighbour 8.3.2.1 reads
/// 4x4 block n = 1 of the 8x8 block on the left (block row 2 * row8) and n = 2 of the one
/// above (block column 2 * col8); for an Intra_8x8 neighbour any 4x4 row or column of the
/// adjacent 8x8 block carries its mode.
pub fn block8_neighbour_modes(b8: usize, modes: &[u8; 4], left: &[ModeNb; 4], top: &[ModeNb; 4]) -> (ModeNb, ModeNb) {
    let (c8, r8) = (b8 % 2, b8 / 2);
    let a = if c8 > 0 {
        ModeNb::mode(modes[b8 - 1])
    } else {
        left[2 * r8]
    };
    let b = if r8 > 0 {
        ModeNb::mode(modes[b8 - 2])
    } else {
        top[2 * c8]
    };
    (a, b)
}
