//! The neighbour window of design 23.1 (decision 7) and 23.2: one context entry per
//! macroblock column, overwritten in place by each macroblock, and a left struct holding
//! the right column of the macroblock to the left and the old entry of its column (the
//! top-left neighbour D). For macroblock x, A is the left struct, B entry x, C entry x + 1
//! and D the saved entry. Absent neighbours read as `CtxEntry::SENTINEL`, whose values need
//! no availability test: counts with the top bit set, modes negative (so the minimum of
//! 8.3.1.1 maps to DC), refIdx -2 against -1 for a list a block does not use.
//!
//! Slices are whole macroblock rows (2.5), so a slice's first row starts from sentinels.

use crate::analysis::MbCtx;
use crate::inter::Mv;
use alloc::vec;
use alloc::vec::Vec;

/// The macroblock type as an entry carries it (Tables 7-11, 7-13, 7-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryKind {
    Unavailable,
    I4x4,
    I8x8,
    I16x16,
    PSkip,
    P16x16,
    P16x8,
    P8x16,
    P8x8,
    BSkip,
    BDirect,
    BL0,
    BL1,
    BBi,
}

const KINDS: [EntryKind; 14] = [
    EntryKind::Unavailable,
    EntryKind::I4x4,
    EntryKind::I8x8,
    EntryKind::I16x16,
    EntryKind::PSkip,
    EntryKind::P16x16,
    EntryKind::P16x8,
    EntryKind::P8x16,
    EntryKind::P8x8,
    EntryKind::BSkip,
    EntryKind::BDirect,
    EntryKind::BL0,
    EntryKind::BL1,
    EntryKind::BBi,
];

/// Bits of `CtxEntry::flags`.
pub mod flag {
    pub const SKIP: u8 = 1;
    pub const INTRA: u8 = 2;
    pub const TRANSFORM_8X8: u8 = 4;
    pub const QP_DELTA: u8 = 8;
    pub const CB_DC: u8 = 16;
    pub const CR_DC: u8 = 32;
    /// coded_block_flag of the Intra16x16DCLevel block.
    pub const LUMA_DC: u8 = 64;
}

/// What later macroblocks of the picture read of one macroblock's bottom row (in the
/// context row) or right column (in the left struct). Blocks are by column for a bottom
/// row and by row for a right column; quadrants likewise (two 8x8 quadrants of each).
/// Residual fields (counts, cbp, the coded flags) are filled by the slice coder
/// (`MbEntries::coded`); the analysis reads only the prediction fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct CtxEntry {
    pub kind: EntryKind,
    pub flags: u8,
    /// coded_block_pattern: luma bits 0-3, chroma bits 4-5.
    pub cbp: u8,
    pub chroma_mode: u8,
    /// TotalCoeff of the four luma 4x4 blocks.
    pub luma: [u8; 4],
    /// TotalCoeff of the two chroma AC blocks of Cb and of Cr.
    pub chroma: [[u8; 2]; 2],
    /// Intra4x4PredMode / Intra8x8PredMode of the four blocks; DC (2) for a macroblock
    /// not coded in Intra_4x4 or Intra_8x8.
    pub modes: [i8; 4],
    /// refIdx per list and quadrant; -1 when the list is unused (or the block is intra).
    pub ref_idx: [[i8; 2]; 2],
    pub mv: [[Mv; 2]; 2],
    /// min(|mvd|, 255) per list, quadrant and component.
    pub mvd: [[[u8; 2]; 2]; 2],
    pub reserved: [u8; 4],
}

const _: () = assert!(core::mem::size_of::<CtxEntry>() == 48);

pub const COUNT_UNAVAILABLE: u8 = 0x80;
pub const MODE_UNAVAILABLE: i8 = -1;
pub const REF_UNUSED: i8 = -1;
pub const REF_UNAVAILABLE: i8 = -2;

/// min(|mvd|, 255) per component: the comparisons of 9.3.3.1.1.7 keep.
pub fn abs_mvd(mvd: Mv) -> [u8; 2] {
    [mvd.x, mvd.y].map(|v| v.unsigned_abs().min(255) as u8)
}

impl CtxEntry {
    pub const SENTINEL: CtxEntry = CtxEntry {
        kind: EntryKind::Unavailable,
        flags: 0,
        cbp: 0,
        chroma_mode: 0,
        luma: [COUNT_UNAVAILABLE; 4],
        chroma: [[COUNT_UNAVAILABLE; 2]; 2],
        modes: [MODE_UNAVAILABLE; 4],
        ref_idx: [[REF_UNAVAILABLE; 2]; 2],
        mv: [[Mv::ZERO; 2]; 2],
        mvd: [[[0; 2]; 2]; 2],
        reserved: [0; 4],
    };

    pub fn available(&self) -> bool {
        self.kind != EntryKind::Unavailable
    }

    /// The entry as six words (little-endian bytes in table order), for drivers that pass
    /// it between threads as edge words.
    pub fn to_words(&self) -> [u64; 6] {
        let mut b = [0u8; 48];
        b[..4].copy_from_slice(&[self.kind as u8, self.flags, self.cbp, self.chroma_mode]);
        b[4..8].copy_from_slice(&self.luma);
        b[8..12].copy_from_slice(self.chroma.as_flattened());
        b[12..16].copy_from_slice(&self.modes.map(|m| m as u8));
        for (o, &r) in b[16..20].iter_mut().zip(self.ref_idx.as_flattened()) {
            *o = r as u8;
        }
        for (i, mv) in self.mv.as_flattened().iter().enumerate() {
            b[20 + 4 * i..22 + 4 * i].copy_from_slice(&mv.x.to_le_bytes());
            b[22 + 4 * i..24 + 4 * i].copy_from_slice(&mv.y.to_le_bytes());
        }
        b[36..44].copy_from_slice(self.mvd.as_flattened().as_flattened());
        b[44..].copy_from_slice(&self.reserved);
        core::array::from_fn(|i| u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().expect("8 bytes")))
    }

    /// Inverse of `to_words`.
    pub fn from_words(words: &[u64; 6]) -> CtxEntry {
        let mut b = [0u8; 48];
        for (i, w) in words.iter().enumerate() {
            b[8 * i..8 * i + 8].copy_from_slice(&w.to_le_bytes());
        }
        let i16_at = |at: usize| i16::from_le_bytes([b[at], b[at + 1]]);
        let mv = |i: usize| Mv::new(i16_at(20 + 4 * i), i16_at(22 + 4 * i));
        CtxEntry {
            kind: KINDS[usize::from(b[0])],
            flags: b[1],
            cbp: b[2],
            chroma_mode: b[3],
            luma: [b[4], b[5], b[6], b[7]],
            chroma: [[b[8], b[9]], [b[10], b[11]]],
            modes: core::array::from_fn(|i| b[12 + i] as i8),
            ref_idx: core::array::from_fn(|l| core::array::from_fn(|q| b[16 + 2 * l + q] as i8)),
            mv: core::array::from_fn(|l| core::array::from_fn(|q| mv(2 * l + q))),
            mvd: core::array::from_fn(|l| core::array::from_fn(|q| [b[36 + 4 * l + 2 * q], b[37 + 4 * l + 2 * q]])),
            reserved: [b[44], b[45], b[46], b[47]],
        }
    }
}

/// A macroblock's two entries: its bottom row (for the row below) and its right column
/// (for the macroblock to its right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbEntries {
    pub bottom: CtxEntry,
    pub right: CtxEntry,
}

/// The neighbours A, B, C and D of one macroblock (6.4.11.1).
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    pub a: &'a CtxEntry,
    pub b: &'a CtxEntry,
    pub c: &'a CtxEntry,
    pub d: &'a CtxEntry,
}

/// The context row of a picture or slice being walked in address order, with its left
/// struct. Entry 0 and entry `width + 1` are sentinels; column x is entry x + 1.
#[derive(Clone, Debug)]
pub struct NbRow {
    row: Vec<CtxEntry>,
    left: CtxEntry,
    top_left: CtxEntry,
}

impl NbRow {
    pub fn new(mb_width: usize) -> NbRow {
        NbRow {
            row: vec![CtxEntry::SENTINEL; mb_width + 2],
            left: CtxEntry::SENTINEL,
            top_left: CtxEntry::SENTINEL,
        }
    }

    /// The window of macroblock `ctx`. A row's first macroblock starts the left struct
    /// from sentinels, and a slice's first row (no macroblock B) the whole row.
    pub fn window(&mut self, ctx: &MbCtx) -> Window<'_> {
        if ctx.mb_x == 0 {
            (self.left, self.top_left) = (CtxEntry::SENTINEL, CtxEntry::SENTINEL);
            if !ctx.avail.b {
                self.row.fill(CtxEntry::SENTINEL);
            }
        }
        let x = ctx.mb_x;
        Window {
            a: &self.left,
            b: &self.row[x + 1],
            c: &self.row[x + 2],
            d: &self.top_left,
        }
    }

    /// Stores macroblock `mb_x`'s entries once it is decided.
    pub fn store(&mut self, mb_x: usize, e: &MbEntries) {
        self.top_left = self.row[mb_x + 1];
        self.row[mb_x + 1] = e.bottom;
        self.left = e.right;
    }

    /// Puts the row above's entry of column `mb_x` in place, for a driver that receives the
    /// row above column by column (before the first window that reads it).
    pub fn put_above(&mut self, mb_x: usize, e: CtxEntry) {
        self.row[mb_x + 1] = e;
    }

    /// Column `mb_x`'s entry: the bottom row of the last macroblock stored there.
    pub fn entry(&self, mb_x: usize) -> &CtxEntry {
        &self.row[mb_x + 1]
    }
}
