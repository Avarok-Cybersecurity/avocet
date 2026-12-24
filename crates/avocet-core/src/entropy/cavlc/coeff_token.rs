//! coeff_token VLCs (Table 9-5, from `data/coeff_token.tsv`) and the choice of column by nC.

use crate::bitstream::Code;
use crate::tsv::Cursor;

const SRC: &[u8] = include_bytes!("../../../data/coeff_token.tsv");

/// `COEFF_TOKEN[column][trailing_ones][total_coeff]`; columns in Table 9-5 order:
/// 0 <= nC < 2, 2 <= nC < 4, 4 <= nC < 8, 8 <= nC, nC == -1, nC == -2.
pub const COEFF_TOKEN: [[[Option<Code>; 17]; 4]; 6] = parse();

const fn parse() -> [[[Option<Code>; 17]; 4]; 6] {
    let mut t = [[[None; 17]; 4]; 6];
    let mut c = Cursor::new(SRC);
    let mut rows = 0;
    while c.next_row() {
        let t1 = c.int() as usize;
        let tc = c.int() as usize;
        let mut col = 0;
        while col < 6 {
            t[col][t1][tc] = c.code();
            col += 1;
        }
        c.row_done();
        rows += 1;
    }
    assert!(rows == 62, "coeff_token.tsv: expected 62 rows");
    t
}

/// The Table 9-5 column for nC.
pub fn column(nc: i32) -> usize {
    match nc {
        -2 => 5,
        -1 => 4,
        0..=1 => 0,
        2..=3 => 1,
        4..=7 => 2,
        n if n >= 8 => 3,
        n => panic!("nC {n} is not defined"),
    }
}

pub fn code(nc: i32, trailing_ones: usize, total_coeff: usize) -> Code {
    COEFF_TOKEN[column(nc)][trailing_ones][total_coeff]
        .unwrap_or_else(|| panic!("no coeff_token for nC {nc}, T1 {trailing_ones}, TC {total_coeff}"))
}

/// `COEFF_TOKEN` without the `Option`: absent entries have length 0.
const DIRECT: [[[Code; 17]; 4]; 6] = {
    let mut out = [[[Code { len: 0, bits: 0 }; 17]; 4]; 6];
    let mut i = 0;
    while i < 6 * 4 * 17 {
        let (col, t1, tc) = (i / 68, i / 17 % 4, i % 17);
        if let Some(c) = COEFF_TOKEN[col][t1][tc] {
            out[col][t1][tc] = c;
        }
        i += 1;
    }
    out
};

/// The column for nC = -2..=16, indexed by nC + 2 (every nC from 8 up is column 3).
const COLUMN_OF: [u8; 19] = {
    let mut out = [0u8; 19];
    let mut i = 0;
    while i < 19 {
        out[i] = match i as i32 - 2 {
            -2 => 5,
            -1 => 4,
            0..=1 => 0,
            2..=3 => 1,
            4..=7 => 2,
            _ => 3,
        };
        i += 1;
    }
    out
};

/// `code` by direct lookup, for the writer's inner loop. Panics on nC below -2 or a
/// combination Table 9-5 does not have.
#[inline(always)]
pub fn code_direct(nc: i32, trailing_ones: usize, total_coeff: usize) -> Code {
    let c = DIRECT[usize::from(COLUMN_OF[(nc.min(16) + 2) as usize])][trailing_ones][total_coeff];
    assert!(
        c.len != 0,
        "no coeff_token for nC {nc}, T1 {trailing_ones}, TC {total_coeff}"
    );
    c
}
