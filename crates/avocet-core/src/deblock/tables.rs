//! alpha', beta' (Table 8-16) and tC0' (Table 8-17), from `data/deblock_*.tsv`.

use crate::tsv::Cursor;

const AB_SRC: &[u8] = include_bytes!("../../data/deblock_alpha_beta.tsv");
const TC0_SRC: &[u8] = include_bytes!("../../data/deblock_tc0.tsv");

/// `ALPHA_BETA[indexA or indexB] = (alpha', beta')`.
pub const ALPHA_BETA: [(u8, u8); 52] = parse_ab();
/// `TC0[indexA][bS - 1]` for bS = 1..=3.
pub const TC0: [[u8; 3]; 52] = parse_tc0();

const fn parse_ab() -> [(u8, u8); 52] {
    let mut out = [(0u8, 0u8); 52];
    let mut c = Cursor::new(AB_SRC);
    let mut n = 0;
    while c.next_row() {
        assert!(c.int() as usize == n, "deblock_alpha_beta.tsv: rows out of order");
        out[n] = (c.int() as u8, c.int() as u8);
        c.row_done();
        n += 1;
    }
    assert!(n == 52, "deblock_alpha_beta.tsv: expected 52 rows");
    out
}

const fn parse_tc0() -> [[u8; 3]; 52] {
    let mut out = [[0u8; 3]; 52];
    let mut c = Cursor::new(TC0_SRC);
    let mut n = 0;
    while c.next_row() {
        assert!(c.int() as usize == n, "deblock_tc0.tsv: rows out of order");
        out[n] = [c.int() as u8, c.int() as u8, c.int() as u8];
        c.row_done();
        n += 1;
    }
    assert!(n == 52, "deblock_tc0.tsv: expected 52 rows");
    out
}
