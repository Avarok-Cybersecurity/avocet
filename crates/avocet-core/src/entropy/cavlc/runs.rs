//! run_before VLCs (Table 9-10, from `data/run_before.tsv`).

use crate::bitstream::{BitWriter, Code};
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

/// The run_before codes of a whole block: `BLOCK[sig]` those of a block whose levels are at
/// the coding-order positions set in `sig`, from the highest down, in one value. A code
/// depends on what lies below its level only (its run, and zerosLeft, the zeros below), so
/// this is also how the runs of a longer block end.
static BLOCK: [(u8, u32); 256] = {
    let mut out = [(0, 0); 256];
    let mut sig = 1;
    while sig < 256 {
        let top = 1u32 << (sig as u32).ilog2();
        let below = sig as u32 ^ top;
        if below != 0 {
            let run = top.ilog2() - below.ilog2() - 1;
            let zeros_left = top.ilog2() - below.count_ones();
            let (n, codes) = out[below as usize];
            out[sig] = if zeros_left == 0 {
                (0, 0)
            } else {
                let c = DIRECT[zeros_left as usize][run as usize];
                // The code goes before the codes of the levels below.
                (c.len + n, (c.bits as u32) << n | codes)
            };
        }
        sig += 1;
    }
    out
};

/// run_before by zerosLeft 0..=15 and run (no code is needed when zerosLeft is 0).
static DIRECT: [[Code; 16]; 16] = {
    let mut out = [[Code { len: 0, bits: 0 }; 16]; 16];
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

/// Writes the run_before codes of a block whose levels are at the coding-order positions
/// set in `sig` (at most 16 bits, at least one level).
#[inline(always)]
pub fn write(w: &mut BitWriter, mut sig: u32) {
    while sig >= 256 {
        let top = sig.ilog2();
        sig ^= 1 << top;
        if sig == 0 {
            return;
        }
        let next = sig.ilog2();
        let zeros_left = top - sig.count_ones();
        if zeros_left == 0 {
            return;
        }
        let c = DIRECT[zeros_left as usize & 15][(top - next - 1) as usize & 15];
        w.code_fitted(c);
    }
    let (len, codes) = BLOCK[sig as usize];
    w.put_fitted(u32::from(len), codes);
}
