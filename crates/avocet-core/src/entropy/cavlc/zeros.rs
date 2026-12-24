//! total_zeros VLCs: Tables 9-7 and 9-8 (4x4 blocks) and 9-9 (a) (4:2:0 chroma DC).

use crate::bitstream::Code;
use crate::tsv::Cursor;

const SRC_4X4: &[u8] = include_bytes!("../../../data/total_zeros_4x4.tsv");
const SRC_CDC: &[u8] = include_bytes!("../../../data/total_zeros_chroma_dc_420.tsv");

/// `TOTAL_ZEROS_4X4[tzVlcIndex - 1][total_zeros]`.
pub const TOTAL_ZEROS_4X4: [[Option<Code>; 16]; 15] = parse::<15, 16>(SRC_4X4);
/// `TOTAL_ZEROS_CHROMA_DC[tzVlcIndex - 1][total_zeros]`.
pub const TOTAL_ZEROS_CHROMA_DC: [[Option<Code>; 4]; 3] = parse::<3, 4>(SRC_CDC);

const fn parse<const T: usize, const Z: usize>(src: &[u8]) -> [[Option<Code>; Z]; T] {
    let mut out = [[None; Z]; T];
    let mut c = Cursor::new(src);
    let mut rows = 0;
    while c.next_row() {
        let tz = c.int() as usize;
        let mut t = 0;
        while t < T {
            out[t][tz] = c.code();
            t += 1;
        }
        c.row_done();
        rows += 1;
    }
    assert!(rows == Z, "total_zeros table: wrong row count");
    out
}

/// The code for `total_zeros` given TotalCoeff (= tzVlcIndex) and maxNumCoeff.
pub fn code(total_zeros: usize, total_coeff: usize, max_num_coeff: usize) -> Code {
    let entry = if max_num_coeff == 4 {
        TOTAL_ZEROS_CHROMA_DC[total_coeff - 1][total_zeros]
    } else {
        TOTAL_ZEROS_4X4[total_coeff - 1][total_zeros]
    };
    entry.unwrap_or_else(|| panic!("no total_zeros code for {total_zeros} with TotalCoeff {total_coeff}"))
}

const fn direct<const T: usize, const Z: usize>(t: [[Option<Code>; Z]; T]) -> [[Code; Z]; T] {
    let mut out = [[Code { len: 0, bits: 0 }; Z]; T];
    let mut i = 0;
    while i < T * Z {
        if let Some(c) = t[i / Z][i % Z] {
            out[i / Z][i % Z] = c;
        }
        i += 1;
    }
    out
}

const DIRECT_4X4: [[Code; 16]; 15] = direct(TOTAL_ZEROS_4X4);
const DIRECT_CHROMA_DC: [[Code; 4]; 3] = direct(TOTAL_ZEROS_CHROMA_DC);

/// `code` by direct lookup (absent entries have length 0 and fail).
#[inline(always)]
pub fn code_direct(total_zeros: usize, total_coeff: usize, max_num_coeff: usize) -> Code {
    let c = if max_num_coeff == 4 {
        DIRECT_CHROMA_DC[total_coeff - 1][total_zeros]
    } else {
        DIRECT_4X4[total_coeff - 1][total_zeros]
    };
    assert!(
        c.len != 0,
        "no total_zeros code for {total_zeros} with TotalCoeff {total_coeff}"
    );
    c
}
