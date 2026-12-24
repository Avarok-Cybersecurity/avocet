//! The CABAC tables other than context initialisation, parsed from `data/cabac_*.tsv`:
//! rangeTabLPS (Table 9-44), the state transitions (Table 9-45), the mb_type bin
//! strings of I, P and B slices and the sub_mb_type ones of P slices (Tables 9-36 to 9-38) and ctxIdxBlockCatOffset
//! (Table 9-40), and the 8x8 significance-map ctxIdxInc (Table 9-43). Bin strings are `Code`s whose most significant bit is binIdx 0.

use crate::bitstream::Code;
use crate::tsv::Cursor;

const RANGE_SRC: &[u8] = include_bytes!("../../../data/cabac_range_lps.tsv");
const TRANS_SRC: &[u8] = include_bytes!("../../../data/cabac_transitions.tsv");
const MB_I_SRC: &[u8] = include_bytes!("../../../data/cabac_mb_type_i.tsv");
const MB_P_SRC: &[u8] = include_bytes!("../../../data/cabac_mb_type_p.tsv");
const MB_B_SRC: &[u8] = include_bytes!("../../../data/cabac_mb_type_b.tsv");
const SUB_P_SRC: &[u8] = include_bytes!("../../../data/cabac_sub_mb_type_p.tsv");
const CAT_SRC: &[u8] = include_bytes!("../../../data/cabac_block_cat_offset.tsv");
const SIG8_SRC: &[u8] = include_bytes!("../../../data/cabac_sig_last_8x8.tsv");

/// `RANGE_LPS[pStateIdx][qCodIRangeIdx]`.
pub const RANGE_LPS: [[u8; 4]; 64] = parse_range();
/// `TRANSITIONS[pStateIdx]` = (transIdxLPS, transIdxMPS).
pub const TRANSITIONS: [(u8, u8); 64] = parse_transitions();
/// Bin strings of mb_type 0..=25 in I slices.
pub const MB_TYPE_I: [Code; 26] = parse_bins::<26>(MB_I_SRC);
/// Bin strings of mb_type 0..=4 in P slices (4, P_8x8ref0, has none); entry 5 is the
/// prefix of every intra mb_type 5..=30.
pub const MB_TYPE_P: [Option<Code>; 6] = parse_opt_bins::<6>(MB_P_SRC);
/// Bin strings of mb_type 0..=22 in B slices; entry 23 is the prefix of every intra
/// mb_type 23..=48.
pub const MB_TYPE_B: [Code; 24] = parse_bins::<24>(MB_B_SRC);
/// Bin strings of sub_mb_type 0..=3 in P slices.
pub const SUB_MB_TYPE_P: [Code; 4] = parse_bins::<4>(SUB_P_SRC);
/// `BLOCK_CAT_OFFSET[ctxBlockCat]` for coded_block_flag, significant_coeff_flag,
/// last_significant_coeff_flag and coeff_abs_level_minus1, in that order.
pub const BLOCK_CAT_OFFSET: [[u16; 4]; 14] = parse_cat();
/// `SIG_LAST_8X8[levelListIdx]` = ctxIdxInc of significant_coeff_flag (frame coded
/// macroblocks) and of last_significant_coeff_flag, for levelListIdx 0..=62.
pub const SIG_LAST_8X8: [(u8, u8); 63] = parse_sig8();

const fn parse_sig8() -> [(u8, u8); 63] {
    let mut t = [(0u8, 0u8); 63];
    let mut c = Cursor::new(SIG8_SRC);
    let mut row = 0;
    while c.next_row() {
        assert!(c.int() as usize == row, "cabac_sig_last_8x8.tsv: rows out of order");
        let (sig, _field, last) = (c.int() as u8, c.int(), c.int() as u8);
        t[row] = (sig, last);
        c.row_done();
        row += 1;
    }
    assert!(row == 63, "cabac_sig_last_8x8.tsv: expected 63 rows");
    t
}

const fn parse_range() -> [[u8; 4]; 64] {
    let mut t = [[0u8; 4]; 64];
    let mut c = Cursor::new(RANGE_SRC);
    let mut row = 0;
    while c.next_row() {
        assert!(c.int() as usize == row, "cabac_range_lps.tsv: rows out of order");
        let mut q = 0;
        while q < 4 {
            t[row][q] = c.int() as u8;
            q += 1;
        }
        c.row_done();
        row += 1;
    }
    assert!(row == 64, "cabac_range_lps.tsv: expected 64 rows");
    t
}

const fn parse_transitions() -> [(u8, u8); 64] {
    let mut t = [(0u8, 0u8); 64];
    let mut c = Cursor::new(TRANS_SRC);
    let mut row = 0;
    while c.next_row() {
        assert!(c.int() as usize == row, "cabac_transitions.tsv: rows out of order");
        t[row] = (c.int() as u8, c.int() as u8);
        c.row_done();
        row += 1;
    }
    assert!(row == 64, "cabac_transitions.tsv: expected 64 rows");
    t
}

const fn parse_opt_bins<const N: usize>(src: &[u8]) -> [Option<Code>; N] {
    let mut t = [None; N];
    let mut c = Cursor::new(src);
    let mut row = 0;
    while c.next_row() {
        assert!(c.int() as usize == row, "cabac bin table: rows out of order");
        t[row] = c.code();
        c.row_done();
        row += 1;
    }
    assert!(row == N, "cabac bin table: wrong row count");
    t
}

const fn parse_bins<const N: usize>(src: &[u8]) -> [Code; N] {
    let opt = parse_opt_bins::<N>(src);
    let mut t = [Code { len: 0, bits: 0 }; N];
    let mut i = 0;
    while i < N {
        t[i] = match opt[i] {
            Some(code) => code,
            None => panic!("cabac bin table: entry without a bin string"),
        };
        i += 1;
    }
    t
}

const fn parse_cat() -> [[u16; 4]; 14] {
    let mut t = [[0u16; 4]; 14];
    let mut c = Cursor::new(CAT_SRC);
    let mut row = 0;
    while c.next_row() {
        assert!(c.int() as usize == row, "cabac_block_cat_offset.tsv: rows out of order");
        let mut e = 0;
        while e < 4 {
            t[row][e] = c.int() as u16;
            e += 1;
        }
        c.row_done();
        row += 1;
    }
    assert!(row == 14, "cabac_block_cat_offset.tsv: expected 14 rows");
    t
}
