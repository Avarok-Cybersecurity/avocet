//! One macroblock's state (design 23.2): what the analysis decides and leaves for the
//! syntax writer, the loop filter's record and the picture, in storage its driver owns and
//! hands from macroblock to macroblock. Nothing in it is cleared in between: `LevelMap`
//! says which levels are this macroblock's.

use super::decision::{LumaMode, MbHead};
use super::rd::RowRate;
use crate::entropy::cabac::{Cabac, Meter};
use crate::inter::Mv;
use crate::transform::bypass::COEFF_MAX;
use crate::transform::scan::{ZIGZAG, ZIGZAG8};
use alloc::boxed::Box;

/// Constructed samples of one macroblock, prior to deblocking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MbPixels {
    pub y: [u8; 256],
    pub cb: [u8; 64],
    pub cr: [u8; 64],
}

impl MbPixels {
    pub const ZERO: MbPixels = MbPixels {
        y: [0; 256],
        cb: [0; 64],
        cr: [0; 64],
    };
}

/// Source samples of one macroblock.
pub type SourceMb = MbPixels;

/// Which levels of a macroblock are not zero: per block one bit for each level by its index
/// in coding order, so TotalCoeff is a bit count, and the coded-block patterns and the CAVLC
/// runs come from the bits; nothing scans the levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelMap {
    /// By luma4x4BlkIdx (bit 0 never set for Intra_16x16, whose DC is `luma_dc`). With the
    /// 8x8 transform entry `4 * b8 + k`, bit `i` is level `4 * i + k` of 8x8 block `b8`: the
    /// four interleaved 4x4 lists of 7.3.5.3.1.
    pub luma: [u16; 16],
    /// The AC levels of Cb's four blocks, then Cr's (bit 0 never set).
    pub chroma: [u16; 8],
    /// Intra16x16DCLevel.
    pub luma_dc: u16,
    /// ChromaDCLevel of Cb and Cr.
    pub chroma_dc: [u8; 2],
}

impl LevelMap {
    pub fn is_empty(&self) -> bool {
        *self == LevelMap::default()
    }

    /// CodedBlockPatternLuma: bit b8 set when 8x8 quadrant b8 has a level. An Intra_16x16
    /// macroblock codes all its AC blocks or none, so its value is 0 or 15.
    pub fn cbp_luma(&self, i16x16: bool) -> u8 {
        let (quads, _) = self.luma.as_chunks::<4>();
        let coded = quads.iter().map(|q| q[0] | q[1] | q[2] | q[3]);
        let bits = coded.enumerate().fold(0, |m, (q, any)| m | u8::from(any != 0) << q);
        if i16x16 && bits != 0 { 15 } else { bits }
    }

    /// CodedBlockPatternChroma: 2 with AC levels, 1 with DC levels only, else 0.
    pub fn cbp_chroma(&self) -> u8 {
        if self.chroma != [0; 8] {
            2
        } else {
            u8::from(self.chroma_dc != [0; 2])
        }
    }
}

/// Every level fits 16 bits: those of a 4x4 block are at most `quant16::PEAK_LEVEL`, the DC
/// and 8x8 ones are capped at `AnalysisParams::max_level`, which is at most `COEFF_MAX`, and
/// a transform-bypass level is a sample difference or a difference of two (|v| <= 510).
const _: () = assert!(COEFF_MAX <= i16::MAX as i32);

/// A quantised level (or bypassed residual) as the state stores it.
#[inline]
pub fn level16(v: i32) -> i16 {
    debug_assert!(i16::try_from(v).is_ok(), "level {v} beyond 16 bits");
    v as i16
}

/// Transform coefficient levels, 16-bit, each block in raster order as the quantiser leaves
/// it. Only entries whose `LevelMap` bit is set are levels of the macroblock; the others
/// hold whatever was there (for a separate DC, the block's DC coefficient).
#[derive(Clone, Debug)]
pub struct Levels {
    /// By luma4x4BlkIdx; with the 8x8 transform entries `4 * b8 .. 4 * b8 + 4` are the 64
    /// raster levels of 8x8 block `b8`.
    pub luma: [[i16; 16]; 16],
    /// The AC levels of Cb's four blocks, then Cr's.
    pub chroma: [[i16; 16]; 8],
    pub luma_dc: [i16; 16],
    /// c00 c01 c10 c11 per component (8-304), which is their coding order.
    pub chroma_dc: [[i16; 4]; 2],
}

impl Levels {
    pub const ZERO: Levels = Levels {
        luma: [[0; 16]; 16],
        chroma: [[0; 16]; 8],
        luma_dc: [0; 16],
        chroma_dc: [[0; 4]; 2],
    };

    /// The levels `map` names, every other entry zero; `t8` with the 8x8 transform.
    pub fn named(&self, map: &LevelMap, t8: bool) -> Levels {
        let mut out = Levels::ZERO;
        if t8 {
            let (from, to) = (self.luma.as_flattened(), out.luma.as_flattened_mut());
            for (n, at) in (0..256).map(|n| (n, 64 * (n / 64) + ZIGZAG8[n % 64])) {
                if map.luma[4 * (n / 64) + n % 4] >> (n % 64 / 4) & 1 != 0 {
                    to[at] = from[at];
                }
            }
        }
        let copy = |to: &mut [i16; 16], from: &[i16; 16], bits: u16| {
            for k in (0..16).filter(|&k| bits >> k & 1 != 0) {
                to[ZIGZAG[k]] = from[ZIGZAG[k]];
            }
        };
        if !t8 {
            (0..16).for_each(|b| copy(&mut out.luma[b], &self.luma[b], map.luma[b]));
        }
        (0..8).for_each(|b| copy(&mut out.chroma[b], &self.chroma[b], map.chroma[b]));
        copy(&mut out.luma_dc, &self.luma_dc, map.luma_dc);
        for (c, k) in (0..8).map(|i| (i / 4, i % 4)) {
            if map.chroma_dc[c] >> k & 1 != 0 {
                out.chroma_dc[c][k] = self.chroma_dc[c][k];
            }
        }
        out
    }
}

/// What the analysis of one macroblock leaves (`MbHead`, the levels its map names, the
/// constructed samples), overwritten by the next one's.
#[derive(Clone, Debug)]
pub struct MbState {
    pub head: MbHead,
    pub levels: Levels,
    pub recon: MbPixels,
    /// The row's rates so far, where the analysis decides by them (`rd`).
    pub rate: Option<Box<RowRate>>,
    /// The row's contexts past this macroblock, where the trial that decided it metered them.
    pub metered: Option<Box<Cabac<Meter>>>,
}

impl MbState {
    /// Takes over everything of `other` but its luma levels and constructed luma.
    pub(super) fn take_all_but_luma(&mut self, other: &MbState) {
        self.head = other.head;
        (self.recon.cb, self.recon.cr) = (other.recon.cb, other.recon.cr);
        (self.levels.chroma, self.levels.chroma_dc) = (other.levels.chroma, other.levels.chroma_dc);
    }

    /// Storage for the first macroblock (nothing of it is read before it is written).
    pub fn new() -> MbState {
        MbState {
            head: MbHead::new(LumaMode::PSkip { mv: Mv::ZERO }, 0, 0),
            levels: Levels::ZERO,
            recon: MbPixels::ZERO,
            rate: None,
            metered: None,
        }
    }
}

impl Default for MbState {
    fn default() -> MbState {
        MbState::new()
    }
}

/// The same macroblock: equal heads, samples, and levels where the maps say there are any.
impl PartialEq for MbState {
    fn eq(&self, other: &MbState) -> bool {
        let named = |s: &MbState| {
            let l = s.levels.named(&s.head.map, s.head.transform_8x8());
            (l.luma, l.chroma, l.luma_dc, l.chroma_dc)
        };
        self.head == other.head && self.recon == other.recon && named(self) == named(other)
    }
}

impl Eq for MbState {}
