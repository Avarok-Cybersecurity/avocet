//! How many levels a macroblock codes, per block. The residual coder knows it from the
//! kernel's mask as it stores each block, so it travels with the levels; the coded-block
//! patterns, the summaries and the deblocking strengths read it instead of the levels.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelCounts {
    /// TotalCoeff by luma4x4BlkIdx (AC only for Intra_16x16).
    pub luma: [u8; 16],
    /// TotalCoeff of the AC levels per component and chroma4x4BlkIdx.
    pub chroma: [[u8; 4]; 2],
    /// Whether Intra16x16DCLevel has a level.
    pub luma_dc: bool,
    /// Whether ChromaDCLevel of Cb and Cr has a level.
    pub chroma_dc: [bool; 2],
}

impl LevelCounts {
    /// The counts of a macroblock's levels (`MbDecision`'s fields), for the coders that do not
    /// take them from a mask.
    pub fn of(
        luma_dc: &[i32; 16],
        luma: &[[i32; 16]; 16],
        chroma_dc: &[[i32; 4]; 2],
        chroma_ac: &[[[i32; 16]; 4]; 2],
    ) -> LevelCounts {
        LevelCounts {
            luma: Self::of_luma(luma),
            chroma: [0, 1].map(|c| [0, 1, 2, 3].map(|b| nonzero(&chroma_ac[c][b]))),
            luma_dc: *luma_dc != [0; 16],
            chroma_dc: chroma_dc.map(|dc| dc != [0; 4]),
        }
    }

    pub fn of_luma(luma: &[[i32; 16]; 16]) -> [u8; 16] {
        core::array::from_fn(|b| nonzero(&luma[b]))
    }

    pub fn is_empty(&self) -> bool {
        *self == LevelCounts::default()
    }
}

/// The number of non-zero levels of a block (a lane-wise compare and sum).
fn nonzero(levels: &[i32; 16]) -> u8 {
    levels.iter().map(|&v| u8::from(v != 0)).sum()
}
