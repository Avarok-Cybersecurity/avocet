//! CAVLC tables (9.2.1-9.2.3; Tables 9-4, 9-5, 9-7, 9-8, 9-9 (a), 9-10). The TSVs are
//! extracted from the standard's text and re-checked by `scripts/extract-tables.py --check`;
//! here twelve entries per table, copied by hand from the standard, pin the parsed tables,
//! and every column must be a prefix-free code.

mod common;

use avocet_core::bitstream::Code;
use avocet_core::entropy::cavlc::{cbp, coeff_token, runs, zeros};
use common::bits;

fn code(c: Option<Code>) -> Option<(u8, u16)> {
    c.map(|c| (c.len, c.bits))
}

fn prefix_free(codes: &[Code], what: &str) {
    for (i, a) in codes.iter().enumerate() {
        for b in &codes[i + 1..] {
            let n = a.len.min(b.len);
            assert!(
                a.bits >> (a.len - n) != b.bits >> (b.len - n),
                "{what}: {a:?} and {b:?} share a prefix"
            );
        }
    }
}

#[test]
fn tables_match_standard() {
    // Table 9-5: (TrailingOnes, TotalCoeff, column, code); columns 0<=nC<2, 2<=nC<4,
    // 4<=nC<8, 8<=nC, nC=-1, nC=-2.
    let coeff_token_anchors = [
        (0, 0, 0, "1"),
        (0, 0, 3, "0000 11"),
        (0, 1, 1, "0010 11"),
        (1, 1, 4, "1"),
        (0, 2, 0, "0000 0111"),
        (2, 2, 2, "1101"),
        (0, 3, 5, "0000 0011 1"),
        (3, 3, 1, "0101"),
        (1, 4, 4, "0000 0011"),
        (0, 5, 3, "0100 00"),
        (2, 15, 0, "0000 0000 0000 1001"),
        (3, 16, 2, "0000 0000 10"),
    ];
    for (t1, tc, col, text) in coeff_token_anchors {
        assert_eq!(
            code(coeff_token::COEFF_TOKEN[col][t1][tc]),
            Some(bits(text)),
            "Table 9-5 T1 {t1} TC {tc} column {col}"
        );
    }
    assert_eq!(
        coeff_token::COEFF_TOKEN[4][0][5],
        None,
        "nC = -1 has at most 4 coefficients"
    );
    assert_eq!(coeff_token::COEFF_TOKEN[0][3][2], None, "TrailingOnes <= TotalCoeff");

    // Tables 9-7 and 9-8: (total_zeros, tzVlcIndex, code).
    let total_zeros_anchors = [
        (0, 1, "1"),
        (15, 1, "0000 0000 1"),
        (9, 2, "0001 1"),
        (13, 3, "0000 00"),
        (2, 4, "0101"),
        (6, 5, "100"),
        (10, 6, "0000 00"),
        (5, 7, "11"),
        (8, 8, "0000 00"),
        (0, 11, "0000"),
        (2, 13, "1"),
        (1, 15, "1"),
    ];
    for (tz, idx, text) in total_zeros_anchors {
        assert_eq!(
            code(zeros::TOTAL_ZEROS_4X4[idx - 1][tz]),
            Some(bits(text)),
            "total_zeros {tz} tzVlcIndex {idx}"
        );
    }
    assert_eq!(zeros::TOTAL_ZEROS_4X4[6][10], None);
    assert_eq!(zeros::TOTAL_ZEROS_4X4[14][2], None);

    // Table 9-9 (a): all nine entries, then the three blank cells.
    let chroma_dc_anchors = [
        (0, 1, "1"),
        (1, 1, "01"),
        (2, 1, "001"),
        (3, 1, "000"),
        (0, 2, "1"),
        (1, 2, "01"),
        (2, 2, "00"),
        (0, 3, "1"),
        (1, 3, "0"),
    ];
    for (tz, idx, text) in chroma_dc_anchors {
        assert_eq!(
            code(zeros::TOTAL_ZEROS_CHROMA_DC[idx - 1][tz]),
            Some(bits(text)),
            "chroma DC total_zeros {tz} tzVlcIndex {idx}"
        );
    }
    for (tz, idx) in [(3, 2), (2, 3), (3, 3)] {
        assert_eq!(zeros::TOTAL_ZEROS_CHROMA_DC[idx - 1][tz], None);
    }

    // Table 9-10: (run_before, zerosLeft with 7 for ">6", code).
    let run_before_anchors = [
        (0, 1, "1"),
        (1, 1, "0"),
        (2, 2, "00"),
        (0, 3, "11"),
        (3, 4, "001"),
        (2, 5, "011"),
        (1, 6, "000"),
        (5, 6, "101"),
        (6, 6, "100"),
        (0, 7, "111"),
        (7, 7, "0001"),
        (14, 7, "0000 0000 001"),
    ];
    for (run, zl, text) in run_before_anchors {
        assert_eq!(
            code(runs::RUN_BEFORE[zl - 1][run]),
            Some(bits(text)),
            "run_before {run} zerosLeft {zl}"
        );
    }
    assert_eq!(runs::RUN_BEFORE[0][2], None);

    // Table 9-4 (a), Intra_4x4 column: (codeNum, coded_block_pattern).
    let cbp_anchors = [
        (0, 47),
        (1, 31),
        (2, 15),
        (3, 0),
        (4, 23),
        (5, 27),
        (6, 29),
        (7, 30),
        (8, 7),
        (12, 39),
        (16, 16),
        (47, 41),
    ];
    for (k, pattern) in cbp_anchors {
        assert_eq!(u32::from(cbp::CODE_NUM[0][pattern]), k, "coded_block_pattern {pattern}");
    }
}

#[test]
fn every_column_is_prefix_free() {
    for (col, t) in coeff_token::COEFF_TOKEN.iter().enumerate() {
        let codes: Vec<Code> = t.iter().flatten().flatten().copied().collect();
        prefix_free(&codes, &format!("coeff_token column {col}"));
    }
    for (i, row) in zeros::TOTAL_ZEROS_4X4.iter().enumerate() {
        prefix_free(
            &row.iter().flatten().copied().collect::<Vec<_>>(),
            &format!("total_zeros tzVlcIndex {}", i + 1),
        );
    }
    for (i, row) in zeros::TOTAL_ZEROS_CHROMA_DC.iter().enumerate() {
        prefix_free(
            &row.iter().flatten().copied().collect::<Vec<_>>(),
            &format!("chroma DC total_zeros {}", i + 1),
        );
    }
    for (i, row) in runs::RUN_BEFORE.iter().enumerate() {
        prefix_free(
            &row.iter().flatten().copied().collect::<Vec<_>>(),
            &format!("run_before zerosLeft {}", i + 1),
        );
    }
}

#[test]
fn nc_selects_the_column() {
    for (nc, col) in [
        (-2, 5),
        (-1, 4),
        (0, 0),
        (1, 0),
        (2, 1),
        (3, 1),
        (4, 2),
        (7, 2),
        (8, 3),
        (16, 3),
    ] {
        assert_eq!(coeff_token::column(nc), col, "nC {nc}");
    }
}
