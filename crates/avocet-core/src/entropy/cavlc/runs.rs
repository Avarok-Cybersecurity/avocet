//! run_before VLCs (Table 9-10, from `data/run_before.tsv`).

use crate::bitstream::Code;
use crate::tsv::Cursor;

const SRC: &[u8] = include_bytes!("../../../data/run_before.tsv");

/// `RUN_BEFORE[min(zerosLeft, 7) - 1][run_before]`; column 6 is zerosLeft > 6.
pub const RUN_BEFORE: [[Option<Code>; 15]; 7] = parse();

const fn parse() -> [[Option<Code>; 15]; 7] {
    let mut out = [[None; 15]; 7];
    let mut c = Cursor::new(SRC);
    let mut rows = 0;
    while c.next_row() {
        let run = c.int() as usize;
        let mut col = 0;
        while col < 7 {
            out[col][run] = c.code();
            col += 1;
        }
        c.row_done();
        rows += 1;
    }
    assert!(rows == 15, "run_before.tsv: expected 15 rows");
    out
}

pub fn code(run_before: usize, zeros_left: usize) -> Code {
    RUN_BEFORE[zeros_left.min(7) - 1][run_before]
        .unwrap_or_else(|| panic!("no run_before code for run {run_before} with zerosLeft {zeros_left}"))
}

/// `RUN_BEFORE` without the `Option`, columns by zerosLeft 0..=15 (column 0 is unused: no
/// run_before is coded when zerosLeft is 0).
const DIRECT: [[Code; 15]; 16] = {
    let mut out = [[Code { len: 0, bits: 0 }; 15]; 16];
    let mut zl = 1;
    while zl < 16 {
        let col = if zl < 7 { zl - 1 } else { 6 };
        let mut run = 0;
        while run < 15 {
            if let Some(c) = RUN_BEFORE[col][run] {
                out[zl][run] = c;
            }
            run += 1;
        }
        zl += 1;
    }
    out
};

/// `code` by direct lookup; fails on a run longer than zerosLeft allows.
#[inline(always)]
pub fn code_direct(run_before: usize, zeros_left: usize) -> Code {
    let c = DIRECT[zeros_left][run_before];
    assert!(
        c.len != 0,
        "no run_before code for run {run_before} with zerosLeft {zeros_left}"
    );
    c
}
