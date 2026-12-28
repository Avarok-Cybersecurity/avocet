//! What the macroblock syntax and the neighbour contexts read about a macroblock's levels
//! (TotalCoeff per block, the coded-block patterns, the DC coded flags), taken once per
//! macroblock from its `LevelMap`, never from the levels.

use crate::analysis::decision::MbHead;

/// `luma` comes first and the size is two 16-byte units, so that each store that fills a
/// summary covers the loads that follow it. A load that spans two stores still on their way to
/// the cache cannot take its bytes from them and waits for both; with `luma` 3 bytes in, every
/// skipped macroblock did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(16))]
pub struct MbSummary {
    /// TotalCoeff by luma4x4BlkIdx (AC only for Intra_16x16; 0 when not coded).
    pub luma: [u8; 16],
    /// TotalCoeff of the chroma AC blocks, by component and chroma4x4BlkIdx.
    pub chroma: [[u8; 4]; 2],
    pub cbp_luma: u8,
    pub cbp_chroma: u8,
    /// coded_block_flag of the Intra16x16DCLevel block (false when not Intra_16x16).
    pub luma_dc_coded: bool,
    /// coded_block_flag of the chroma DC blocks (Cb, Cr).
    pub chroma_dc_coded: [bool; 2],
}

// The layout the stores and loads above depend on; a field change that breaks it fails here.
const _: () = assert!(core::mem::offset_of!(MbSummary, luma) == 0);
const _: () = assert!(size_of::<MbSummary>() == 32);
const _: () = assert!(align_of::<MbSummary>() == 16);

impl MbSummary {
    /// A macroblock without a level: every skipped one (7.3.4 codes no residual for it).
    pub const EMPTY: MbSummary = MbSummary {
        luma: [0; 16],
        chroma: [[0; 4]; 2],
        cbp_luma: 0,
        cbp_chroma: 0,
        luma_dc_coded: false,
        chroma_dc_coded: [false; 2],
    };

    pub fn of(h: &MbHead) -> MbSummary {
        if h.is_skip() {
            return MbSummary::EMPTY;
        }
        let (m, i16x16) = (&h.map, h.is_i16x16());
        let chroma = m.chroma.map(|sig| sig.count_ones() as u8);
        MbSummary {
            luma: m.luma.map(|sig| sig.count_ones() as u8),
            chroma: [[0, 1, 2, 3], [4, 5, 6, 7]].map(|c| c.map(|b| chroma[b])),
            cbp_luma: m.cbp_luma(i16x16),
            cbp_chroma: m.cbp_chroma(),
            luma_dc_coded: i16x16 && m.luma_dc != 0,
            chroma_dc_coded: m.chroma_dc.map(|sig| sig != 0),
        }
    }
}
