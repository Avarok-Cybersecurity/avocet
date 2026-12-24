//! me(v) for coded_block_pattern (9.1.2, Table 9-4 (a), from `data/cbp_mapping.tsv`).

use crate::tsv::Cursor;

const SRC: &[u8] = include_bytes!("../../../data/cbp_mapping.tsv");

/// codeNum for each coded_block_pattern value: `[intra 4x4/8x8, inter]`.
pub const CODE_NUM: [[u8; 48]; 2] = parse();

const fn parse() -> [[u8; 48]; 2] {
    let mut out = [[u8::MAX; 48]; 2];
    let mut c = Cursor::new(SRC);
    let mut rows = 0;
    while c.next_row() {
        let code_num = c.int() as u8;
        let intra = c.int() as usize;
        let inter = c.int() as usize;
        c.row_done();
        assert!(
            out[0][intra] == u8::MAX && out[1][inter] == u8::MAX,
            "cbp_mapping.tsv: duplicate cbp"
        );
        out[0][intra] = code_num;
        out[1][inter] = code_num;
        rows += 1;
    }
    assert!(rows == 48, "cbp_mapping.tsv: expected 48 rows");
    out
}

/// codeNum of coded_block_pattern = luma + 16 * chroma for an Intra_4x4 macroblock.
pub fn intra_code_num(luma: u8, chroma: u8) -> u32 {
    u32::from(CODE_NUM[0][usize::from(luma) + 16 * usize::from(chroma)])
}

/// codeNum of coded_block_pattern = luma + 16 * chroma for an inter macroblock.
pub fn inter_code_num(luma: u8, chroma: u8) -> u32 {
    u32::from(CODE_NUM[1][usize::from(luma) + 16 * usize::from(chroma)])
}
